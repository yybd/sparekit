//! Every test builds its own throwaway repo with worktrees in a temp dir, and points
//! sparekit's state and host data at that temp dir too. No real repo is touched.
//!
//! Unix only until stage 9.5 (worktrees) opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

use sparekit_core::{remove, removal_summary, scan, Config, ScanReport, State, Worktree};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Fx {
    tmp: TempDir,
    root: PathBuf,
    repo: PathBuf,
    cfg: Config,
}

/// Run SQL on a database file, as its owner would. What the last query gives, a row a line.
fn run_sql(db: impl AsRef<Path>, text: impl AsRef<str>) -> String {
    let c = rusqlite::Connection::open(db.as_ref()).unwrap();
    let mut out = String::new();
    use rusqlite::fallible_iterator::FallibleIterator;
    let mut all = rusqlite::Batch::new(&c, text.as_ref());
    while let Some(mut st) = all.next().unwrap() {
        if st.column_count() == 0 {
            st.execute([]).unwrap();
            continue;
        }
        let mut rows = st.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            let v: rusqlite::types::Value = r.get(0).unwrap();
            out.push_str(&match v {
                rusqlite::types::Value::Integer(n) => n.to_string(),
                rusqlite::types::Value::Text(t) => t,
                other => format!("{other:?}"),
            });
            out.push('\n');
        }
    }
    out
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        // No maintenance left running in the folder after a commit (git 2.47 starts it in
        // the background): it is a git working there, and a scan rightly sees it.
        .env("GIT_CONFIG_COUNT", "2")
        .env("GIT_CONFIG_KEY_0", "maintenance.auto")
        .env("GIT_CONFIG_VALUE_0", "false")
        .env("GIT_CONFIG_KEY_1", "gc.auto")
        .env("GIT_CONFIG_VALUE_1", "0")
        .arg("-C")
        .arg(dir)
        .args([
            "-c", "user.name=sparekit-test",
            "-c", "user.email=test@example.invalid",
            "-c", "commit.gpgsign=false",
            "-c", "init.defaultBranch=main",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn commit(dir: &Path, file: &str, text: &str) {
    fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", &format!("edit {file}")]);
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let root = base.join("root");
    let repo = root.join("proj");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join(".gitignore"), "node_modules/\n").unwrap();
    git(&repo, &["add", ".gitignore"]);
    commit(&repo, "README", "hello\n");
    let cfg = Config::isolated(base.join("state"));
    Fx { tmp, root, repo, cfg }
}

impl Fx {
    fn add(&self, name: &str) -> PathBuf {
        let p = self.repo.join(".claude/worktrees").join(name);
        git(&self.repo, &["worktree", "add", "-q", "-b", name, p.to_str().unwrap()]);
        p
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, std::slice::from_ref(&self.root)).expect("scan")
    }
    fn branch_exists(&self, b: &str) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(&self.repo)
            .args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")])
            .output()
            .unwrap()
            .status
            .success()
    }
}

fn find<'a>(r: &'a ScanReport, p: &Path) -> &'a Worktree {
    r.worktrees
        .iter()
        .find(|w| w.dir() == p)
        .unwrap_or_else(|| panic!("{} not in scan: {:#?}", p.display(), r.worktrees))
}

#[test]
fn merged_clean_worktree_is_removed_and_logged() {
    let f = fx();
    let wt = f.add("feat");
    commit(&wt, "a.txt", "a\n");
    git(&f.repo, &["merge", "-q", "--ff-only", "feat"]);

    let r = f.scan();
    assert_eq!(r.worktrees.len(), 1, "the main worktree is never listed");
    let w = find(&r, &wt);
    assert_eq!(w.wt().merged, Some(true));
    assert_eq!(w.wt().merged_how.as_deref(), Some("ancestor"));
    assert_eq!(w.wt().dirty, Some(0));
    assert!(w.removable, "{:?}", w.holdings);
    assert!(w.size_bytes.unwrap() > 0);

    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0]);
    assert!(rep.results[0].freed_bytes.is_some());
    assert!(!wt.exists());
    assert!(f.branch_exists("feat"), "git worktree remove keeps the branch");

    let log = fs::read_to_string(f.cfg.state_dir.join("log.jsonl")).unwrap();
    assert!(log.contains("\"outcome\":\"removed\"") && log.contains(&w.id));
}

#[test]
fn untracked_file_blocks_removal() {
    let f = fx();
    let wt = f.add("wip");
    fs::write(wt.join("notes.txt"), "unsaved work\n").unwrap();

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().dirty, Some(1));
    assert!(!w.removable);

    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(wt.join("notes.txt").exists());
}

#[test]
fn ignored_build_output_does_not_block() {
    let f = fx();
    let wt = f.add("build");
    fs::create_dir_all(wt.join("node_modules/pkg")).unwrap();
    fs::write(wt.join("node_modules/pkg/index.js"), vec![b'x'; 200_000]).unwrap();

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().dirty, Some(0));
    assert!(w.removable, "{:?}", w.holdings);
    assert!(w.size_bytes.unwrap() >= 200_000);
    let nm = w.wt().parts.iter().find(|p| p.name == "node_modules").expect("node_modules part");
    assert!(nm.bytes >= 200_000 && nm.comes_back.contains("npm"), "{nm:?}");
    assert!(w.wt().ignored_other.is_empty(), "build output isn't a loss: {:?}", w.wt().ignored_other);
    assert!(removal_summary(w).contains("node_modules"));

    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0]);
    assert!(!wt.exists());
}

#[test]
fn a_finished_package_in_a_build_folder_keeps_the_worktree() {
    let f = fx();
    // A name outside ASCII: git quotes it unless told not to.
    let dirs = [("plain", "dist"), ("hebrew", "\u{5d0}\u{5d1}/dist")];
    fs::write(f.repo.join(".gitignore"), "node_modules/\ndist/\n").unwrap();
    git(&f.repo, &["commit", "-qam", "ignore dist"]);
    for (name, dist) in dirs {
        let wt = f.add(name);
        commit(&wt, "a.txt", "a\n");
        let d = wt.join(dist);
        fs::create_dir_all(&d).unwrap();
        // A committed file beside it, so git names the build folder and not its parent
        // (a parent with nothing but ignored files is copied out whole instead).
        fs::write(d.parent().unwrap().join("b.txt"), "b\n").unwrap();
        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-qm", "b"]);
        let s = f.scan();
        assert!(find(&s, &wt).removable, "{:?}", find(&s, &wt).holdings);
        let id = find(&s, &wt).id.clone();

        // Made after the scan: the recheck sees it.
        fs::write(d.join("App-1.0.dmg"), "signed").unwrap();
        let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
        assert_eq!(rep.results[0].outcome, "refused", "{name}");
        assert!(d.join("App-1.0.dmg").is_file());

        let s = f.scan();
        let w = find(&s, &wt);
        assert!(!w.removable);
        assert_eq!(w.wt().release_files, ["App-1.0.dmg"]);
        assert!(w.why()[0].contains("App-1.0.dmg"), "{:?}", w.holdings);

        // Moved out, the worktree can go.
        fs::rename(d.join("App-1.0.dmg"), f.tmp.path().join("App-1.0.dmg")).unwrap();
        let s = f.scan();
        assert!(find(&s, &wt).removable);
    }
}

#[test]
fn unmerged_branch_is_removable_and_branch_kept() {
    let f = fx();
    let wt = f.add("idea");
    commit(&wt, "b.txt", "b\n");
    let head = git(&wt, &["rev-parse", "HEAD"]);

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().merged, Some(false));
    assert_eq!(w.wt().ahead, Some(1));
    assert!(w.removable, "{:?}", w.holdings);
    assert!(w.wt().notes.iter().any(|n| n.contains("keeps the branch")));

    remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert!(!wt.exists());
    assert_eq!(git(&f.repo, &["rev-parse", "idea"]), head, "the commit survives on its branch");
}

#[test]
fn squash_merge_counts_as_merged() {
    let f = fx();
    let wt = f.add("sq");
    commit(&wt, "c.txt", "one\n");
    commit(&wt, "c.txt", "two\n");
    commit(&wt, "d.txt", "three\n");
    git(&f.repo, &["merge", "-q", "--squash", "sq"]);
    git(&f.repo, &["commit", "-q", "-m", "squashed"]);

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().merged, Some(true), "{w:#?}");
    assert_eq!(w.wt().merged_how.as_deref(), Some("squash"));
}

#[test]
fn cherry_picked_commits_count_as_merged() {
    let f = fx();
    let wt = f.add("cp");
    commit(&wt, "e.txt", "e\n");
    let sha = git(&wt, &["rev-parse", "HEAD"]);
    commit(&f.repo, "other.txt", "main moved on\n");
    git(&f.repo, &["cherry-pick", sha.trim()]);

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().merged, Some(true), "{w:#?}");
    assert_eq!(w.wt().merged_how.as_deref(), Some("cherry-picked"));
}

#[test]
fn locked_worktree_is_kept() {
    let f = fx();
    let wt = f.add("locked");
    git(&f.repo, &["worktree", "lock", "--reason", "on a USB disk", wt.to_str().unwrap()]);

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().locked.as_deref(), Some("on a USB disk"));
    assert!(!w.removable);
    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(wt.exists());
}

#[test]
fn process_working_inside_blocks_removal() {
    let f = fx();
    let wt = f.add("busy");
    let mut child = Command::new("sleep").arg("30").current_dir(&wt).spawn().unwrap();
    let r = f.scan();
    let w = find(&r, &wt).clone();
    child.kill().ok();
    child.wait().ok();
    assert!(
        w.wt().in_use.iter().any(|p| p.pid == child.id() as i32),
        "{:?} / {:?}",
        w.wt().in_use,
        w.errors
    );
    assert!(!w.removable);
}

#[test]
fn process_that_starts_after_the_scan_blocks_removal() {
    let f = fx();
    let wt = f.add("late");
    let r = f.scan();
    let id = find(&r, &wt).id.clone();
    assert!(find(&r, &wt).removable);

    let mut child = Command::new("sleep").arg("30").current_dir(&wt).spawn().unwrap();
    let rep = remove(&f.cfg, &[id], false, "test").unwrap();
    child.kill().ok();
    child.wait().ok();
    assert_eq!(rep.results[0].outcome, "refused", "{:?}", rep.results[0]);
    assert!(wt.exists());
}

#[test]
fn detached_head_with_own_commits_is_kept() {
    let f = fx();
    let wt = f.repo.join(".claude/worktrees/det");
    git(&f.repo, &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
    commit(&wt, "f.txt", "f\n");

    let r = f.scan();
    let w = find(&r, &wt);
    assert!(w.wt().detached);
    assert!(!w.removable);
    assert!(w.why().iter().any(|b| b.contains("detached")));
}

#[test]
fn changes_after_the_scan_are_caught_by_the_recheck() {
    let f = fx();
    let a = f.add("a");
    let b = f.add("b");
    let r = f.scan();
    let (ia, ib) = (find(&r, &a).id.clone(), find(&r, &b).id.clone());

    commit(&a, "new.txt", "new\n");
    fs::write(b.join("draft.txt"), "draft\n").unwrap();

    let rep = remove(&f.cfg, &[ia, ib, "fffffff".into()], false, "test").unwrap();
    let reasons: Vec<_> = rep.results.iter().map(|x| (x.outcome.as_str(), x.reason.clone().unwrap_or_default())).collect();
    assert_eq!(reasons[0].0, "refused");
    assert!(reasons[0].1.contains("new commits"), "{reasons:?}");
    assert_eq!(reasons[1].0, "refused");
    assert!(reasons[1].1.contains("uncommitted"), "{reasons:?}");
    assert_eq!(reasons[2].0, "refused");
    assert!(reasons[2].1.contains("not an id"), "{reasons:?}");
    assert!(a.exists() && b.exists());
}

#[test]
fn dry_run_removes_nothing() {
    let f = fx();
    let wt = f.add("dry");
    let r = f.scan();
    let rep = remove(&f.cfg, &[find(&r, &wt).id.clone()], true, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "would-remove");
    assert!(wt.exists());
}

#[test]
fn one_removal_at_a_time() {
    let f = fx();
    let wt = f.add("lock");
    let r = f.scan();
    let _held = State::new(&f.cfg.state_dir).try_lock().unwrap();
    let err = remove(&f.cfg, &[find(&r, &wt).id.clone()], false, "test").unwrap_err();
    assert!(err.contains("Another sparekit removal"), "{err}");
    assert!(wt.exists());
}

#[test]
fn remove_without_a_scan_refuses() {
    let f = fx();
    let err = remove(&f.cfg, &["abc1234".into()], false, "test").unwrap_err();
    assert!(err.contains("No scan yet"), "{err}");
}

#[test]
fn worktree_outside_the_roots_is_not_listed() {
    let f = fx();
    let outside = f.tmp.path().join("elsewhere");
    git(&f.repo, &["worktree", "add", "-q", "-b", "out", outside.to_str().unwrap()]);
    let r = f.scan();
    assert!(r.worktrees.is_empty(), "{:#?}", r.worktrees);
}

// --- Host data: the Claude desktop app's lease registry, and the recency fallback.

fn desktop(f: &mut Fx, schema: u32, wt: &Path, archived: bool) {
    let dir = f.tmp.path().join("desktop");
    let sessions = dir.join("claude-code-sessions/acct/org");
    fs::create_dir_all(&sessions).unwrap();
    let reg = serde_json::json!({
        "schemaVersion": schema,
        "worktrees": { "w1": { "name": "w1", "path": wt, "leasedBy": "local_s1" } }
    });
    fs::write(dir.join("git-worktrees.json"), reg.to_string()).unwrap();
    let sess = serde_json::json!({
        "sessionId": "local_s1", "title": "Fix the parser", "isArchived": archived,
        "lastActivityAt": 1_000_000_000_000u64
    });
    fs::write(sessions.join("local_s1.json"), sess.to_string()).unwrap();
    f.cfg.claude_desktop_dir = Some(dir);
}

#[test]
fn open_desktop_session_holds_its_worktree_however_old() {
    let mut f = fx();
    let wt = f.add("leased");
    desktop(&mut f, 2, &wt, false);
    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().source, "claude-desktop");
    assert_eq!(w.wt().held.as_ref().map(|h| h.by.as_str()), Some("claude-desktop"));
    assert!(w.why().iter().any(|b| b.contains("Fix the parser")));
    assert!(!w.removable);
}

#[test]
fn archived_desktop_session_releases_its_worktree() {
    let mut f = fx();
    let wt = f.add("done");
    desktop(&mut f, 2, &wt, true);
    let r = f.scan();
    let w = find(&r, &wt);
    assert!(w.wt().held.is_none(), "{:?}", w.wt().held);
    assert!(w.removable, "{:?}", w.holdings);

    // Archiving ends the session's hold, not the recency rule: the folder was worked in today.
    f.cfg.recent_days = 7;
    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().held.as_ref().map(|h| h.by.as_str()), Some("recent"), "{:?}", w.holdings);
    assert!(!w.removable && w.wt().lease.as_deref() == Some("archived"));
}

#[test]
fn unknown_registry_schema_keeps_the_worktree() {
    let mut f = fx();
    let wt = f.add("future");
    desktop(&mut f, 3, &wt, true);
    f.cfg.recent_days = 7;
    let r = f.scan();
    assert!(r.notes.iter().any(|n| n.contains("schema version")));
    let w = find(&r, &wt);
    assert_eq!(w.wt().held.as_ref().map(|h| h.by.as_str()), Some("recent"));
    assert!(!w.removable);
}

#[test]
fn recently_touched_worktree_counts_as_held() {
    let mut f = fx();
    let wt = f.add("fresh");
    f.cfg.recent_days = 7;
    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().held.as_ref().map(|h| h.by.as_str()), Some("recent"));
    assert!(!w.removable);
}

#[test]
fn running_claude_code_session_is_named() {
    let mut f = fx();
    let wt = f.add("cli");
    let mut child = Command::new("sleep").arg("30").current_dir(&wt).spawn().unwrap();
    let sdir = f.tmp.path().join("sessions");
    fs::create_dir_all(&sdir).unwrap();
    let s = serde_json::json!({ "pid": child.id(), "cwd": wt, "name": "Refactor auth" });
    fs::write(sdir.join(format!("{}.json", child.id())), s.to_string()).unwrap();
    f.cfg.claude_sessions_dir = Some(sdir);
    let r = f.scan();
    child.kill().ok();
    child.wait().ok();
    let w = find(&r, &wt);
    assert!(w.why().iter().any(|b| b.contains("Refactor auth")), "{:?}", w.holdings);
}

#[test]
fn ignored_files_that_are_not_build_output_are_copied_out_and_restored() {
    let f = fx();
    fs::write(f.repo.join(".gitignore"), "node_modules/\n.env\nlocal/\n").unwrap();
    git(&f.repo, &["commit", "-qam", "ignore .env"]);
    let wt = f.add("env");
    fs::write(wt.join(".env"), "TOKEN=local\n").unwrap();
    fs::create_dir_all(wt.join("local/deep")).unwrap();
    fs::write(wt.join("local/deep/notes.txt"), "mine\n").unwrap();
    fs::create_dir_all(wt.join("node_modules/x")).unwrap();
    fs::write(wt.join("node_modules/x/index.js"), "1").unwrap();

    let r = f.scan();
    let w = find(&r, &wt);
    assert_eq!(w.wt().ignored_other, vec![".env".to_string(), "local".to_string()]);
    assert!(w.wt().keeps_copy && w.removable, "{:?}", w.holdings);
    let s = removal_summary(w);
    assert!(s.contains(".env") && s.contains("copied out first"), "{s}");

    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    let res = &rep.results[0];
    assert_eq!(res.outcome, "removed", "{:?}", res.reason);
    let saved = res.saved.clone().expect("a copy");
    assert!(saved.starts_with(&f.cfg.state_dir), "{saved:?}");
    assert_eq!(fs::read_to_string(saved.join(".env")).unwrap(), "TOKEN=local\n");
    assert!(saved.join("local/deep/notes.txt").is_file());
    assert!(!saved.join("node_modules").exists(), "build output isn't copied");
    assert!(!wt.exists());

    let list = sparekit_core::removed(&f.cfg).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].restorable, "{:?}", list[0].why_not);

    let back = sparekit_core::restore(&f.cfg, std::slice::from_ref(&w.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert_eq!(fs::read_to_string(wt.join(".env")).unwrap(), "TOKEN=local\n");
    assert_eq!(fs::read_to_string(wt.join("local/deep/notes.txt")).unwrap(), "mine\n");
    assert!(wt.join("README").is_file());
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "env");
    assert!(!saved.exists(), "the copy goes once it's all back");

    assert!(sparekit_core::removed(&f.cfg).unwrap().is_empty());
    let again = sparekit_core::restore(&f.cfg, std::slice::from_ref(&w.id), "test").unwrap();
    assert_eq!(again[0].outcome, "refused");
}

#[test]
fn ignored_files_too_large_to_copy_keep_the_worktree() {
    let mut f = fx();
    f.cfg.save_limit_bytes = 1;
    fs::write(f.repo.join(".gitignore"), "node_modules/\n.env\n").unwrap();
    git(&f.repo, &["commit", "-qam", "ignore .env"]);
    let wt = f.add("big");
    fs::write(wt.join(".env"), "TOKEN=local\n").unwrap();

    let r = f.scan();
    let w = find(&r, &wt);
    assert!(!w.wt().keeps_copy && !w.removable);
    assert!(w.why().iter().any(|b| b.contains("too large")), "{:?}", w.holdings);
    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(wt.join(".env").is_file());
}

#[test]
fn restore_refuses_when_something_is_at_the_path() {
    let f = fx();
    let wt = f.add("busy");
    let w = find(&f.scan(), &wt).clone();
    assert_eq!(remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap().results[0].outcome, "removed");
    fs::create_dir_all(&wt).unwrap();
    fs::write(wt.join("other"), "x").unwrap();
    let back = sparekit_core::restore(&f.cfg, std::slice::from_ref(&w.id), "test").unwrap();
    assert_eq!(back[0].outcome, "refused");
    assert!(back[0].reason.as_deref().unwrap_or("").contains("already at"), "{:?}", back[0].reason);
    assert_eq!(fs::read_to_string(wt.join("other")).unwrap(), "x");
}

#[test]
fn restore_without_the_branch_comes_back_detached() {
    let f = fx();
    let wt = f.add("gone");
    commit(&wt, "a.txt", "a\n");
    git(&f.repo, &["merge", "-q", "--ff-only", "gone"]);
    let w = find(&f.scan(), &wt).clone();
    assert!(w.removable, "{:?}", w.holdings);
    assert_eq!(remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap().results[0].outcome, "removed");
    git(&f.repo, &["branch", "-q", "-D", "gone"]);
    let back = sparekit_core::restore(&f.cfg, std::slice::from_ref(&w.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(back[0].notes.iter().any(|n| n.contains("detached")), "{:?}", back[0].notes);
    assert!(wt.join("a.txt").is_file());
}

/// The same worktree removed, restored and removed again is two removals: restoring one
/// never brings back the other.
#[test]
fn each_removal_is_restored_by_its_own_handle() {
    let f = fx();
    let wt = f.add("twice");
    let removal = |f: &Fx| -> String {
        let w = find(&f.scan(), &wt).clone();
        assert_eq!(remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap().results[0].outcome, "removed");
        let waiting = sparekit_core::removed(&f.cfg).unwrap();
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        waiting[0].removal.clone()
    };
    let first = removal(&f);
    assert_eq!(sparekit_core::restore(&f.cfg, std::slice::from_ref(&first), "test").unwrap()[0].outcome, "restored");
    let second = removal(&f);
    assert_ne!(first, second);
    let old = sparekit_core::restore(&f.cfg, std::slice::from_ref(&first), "test").unwrap();
    assert_eq!(old[0].outcome, "refused", "the first came back already: {old:?}");
    assert!(!wt.exists());
    assert_eq!(sparekit_core::restore(&f.cfg, std::slice::from_ref(&second), "test").unwrap()[0].outcome, "restored");
    assert!(wt.is_dir());
    let h = sparekit_core::proof::history(&f.cfg).unwrap();
    assert_eq!(h.len(), 2);
    assert!(h.iter().all(|r| r.restored_at.is_some()) && h[0].removal != h[1].removal, "{h:?}");
}

#[test]
fn the_scan_says_what_it_looked_at() {
    let f = fx();
    f.add("x");
    let r = f.scan();
    assert!(r.sources.iter().any(|s| s.contains("Git repos under")), "{:?}", r.sources);
    assert!(r.sources.iter().any(|s| s.contains("Processes working inside a folder")), "{:?}", r.sources);
}

fn codex_db(dir: &Path, rows: &[(&Path, &str, i64)]) {
    fs::create_dir_all(dir).unwrap();
    let mut sql = String::from(
        "create table threads (id text primary key, cwd text not null, title text not null, \
         updated_at integer not null, archived integer not null default 0);",
    );
    for (i, (cwd, title, archived)) in rows.iter().enumerate() {
        sql.push_str(&format!(
            "insert into threads values ('t{i}', '{}', '{title}', strftime('%s','now'), {archived});",
            cwd.display()
        ));
    }
    run_sql(dir.join("state_5.sqlite"), sql);
}

#[test]
fn an_open_codex_thread_holds_its_worktree_and_an_archived_one_does_not() {
    let mut f = fx();
    let open = f.add("codex-open");
    let archived = f.add("codex-done");
    let codex = f.tmp.path().join("codex");
    codex_db(&codex, &[(&open, "Fix the parser", 0), (&archived, "Old task", 1)]);
    f.cfg.chat_dir("codex", codex);

    let r = f.scan();
    assert_eq!(r.scope.chat("codex").unwrap().state, "read");
    assert_eq!((r.scope.chat("codex").unwrap().threads, r.scope.chat("codex").unwrap().open), (2, 1));
    let w = find(&r, &open);
    assert!(!w.removable);
    assert_eq!(w.wt().source, "codex");
    assert!(w.why().iter().any(|b| b.contains("Fix the parser")), "{:?}", w.holdings);
    let w = find(&r, &archived);
    assert!(w.removable, "{:?}", w.holdings);
}

#[test]
fn an_unreadable_codex_record_is_reported_and_keeps_every_worktree() {
    let mut f = fx();
    let wt = f.add("codex-x");
    let codex = f.tmp.path().join("codex");
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("state_5.sqlite"), "not a database").unwrap();
    f.cfg.chat_dir("codex", codex);
    let r = f.scan();
    assert_eq!(r.scope.chat("codex").unwrap().state, "unreadable");
    assert!(r.notes.iter().chain(&r.other_notes).any(|n| n.contains("Codex")), "{:?} {:?}", r.notes, r.other_notes);
    // A thread in it may work in this worktree: what couldn't be checked counts as in use.
    let w = find(&r, &wt);
    assert!(!w.removable);
    assert!(w.why().iter().any(|b| b.contains("Codex's conversation list couldn't be read")), "{:?}", w.holdings);
}

/// `rows`: conversation, folders as Antigravity writes them, title, archived.
fn antigravity_db(dir: &Path, rows: &[(&str, &str, &str, i64)]) {
    fs::create_dir_all(dir).unwrap();
    let mut sql = String::from(
        "create table conversation_summaries (conversation_id text, title text, last_modified_time datetime, workspace_uris text);\
         create virtual table conversations_fts using fts5(conversation_id unindexed, archived unindexed, title);",
    );
    for (id, dirs, title, archived) in rows {
        sql.push_str(&format!(
            "insert into conversation_summaries values ('{id}', '{title}', strftime('%Y-%m-%d %H:%M:%S','now') || '.5+00:00', '{dirs}');\
             insert into conversations_fts values ('{id}', {archived}, '{title}');"
        ));
    }
    run_sql(dir.join("conversation_summaries.db"), sql);
}

#[test]
fn an_open_antigravity_conversation_holds_its_worktree_and_an_archived_one_does_not() {
    let mut f = fx();
    let (open, archived, second) = (f.add("ag-open"), f.add("ag-done"), f.add("ag-cli"));
    let home = f.tmp.path().join("gemini");
    let uri = |p: &Path| format!("[\"file://{}\"]", p.display().to_string().replace('-', "%2D"));
    antigravity_db(
        &home.join("antigravity"),
        &[("a", &uri(&open), "Fix the parser", 0), ("b", &uri(&archived), "Old task", 1), ("c", "", "No folder", 0)],
    );
    // The command's own list repeats some of the app's, and doesn't say they are archived.
    antigravity_db(&home.join("antigravity-cli"), &[("b", &uri(&archived), "Old task", 0), ("d", &uri(&second), "From the terminal", 0)]);
    // A repeat carries the time the app's list has. One with a later time is in the cases
    // of `evidence.rs`: the conversation went on after it was archived.
    for d in ["antigravity", "antigravity-cli"] {
        run_sql(home.join(d).join("conversation_summaries.db"), "update conversation_summaries set last_modified_time = '2026-01-01 00:00:00.5+00:00' where conversation_id = 'b'");
    }
    f.cfg.chat_dir("antigravity", home.clone());

    let r = f.scan();
    assert_eq!(r.scope.chat("antigravity").unwrap().state, "read");
    assert_eq!((r.scope.chat("antigravity").unwrap().threads, r.scope.chat("antigravity").unwrap().open), (4, 3));
    let w = find(&r, &open);
    assert!(!w.removable && w.wt().source == "antigravity");
    assert!(w.why().iter().any(|b| b.contains("Fix the parser")), "{:?}", w.holdings);
    assert!(w.users.iter().any(|h| h.who == "Antigravity"), "{:?}", w.users);
    assert!(!find(&r, &second).removable);
    assert!(find(&r, &archived).removable, "{:?}", find(&r, &archived).holdings);

    // One of the lists can't be read: what it would have said isn't known.
    fs::write(home.join("antigravity-cli/conversation_summaries.db"), "not a database").unwrap();
    let r = f.scan();
    assert_eq!(r.scope.chat("antigravity").unwrap().state, "unreadable");
    assert!(!find(&r, &archived).removable);
}

/// `rows`: chat, its own data, its line in the list, archived.
fn cursor_db(dir: &Path, rows: &[(&str, String, String, i64)]) {
    let dir = dir.join("User/globalStorage");
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("state.vscdb");
    fs::remove_file(&db).ok();
    let mut sql = String::from(
        "create table composerHeaders (composerId text primary key, createdAt integer, lastUpdatedAt integer, isArchived integer, value text);\
         create table cursorDiskKV (key text unique on conflict replace, value blob);",
    );
    for (id, data, head, archived) in rows {
        sql.push_str(&format!(
            "insert into composerHeaders values ('{id}', strftime('%s','now') * 1000, null, {archived}, '{head}');\
             insert into cursorDiskKV values ('composerData:{id}', cast('{data}' as blob));"
        ));
    }
    run_sql(db, sql);
}

#[test]
fn an_open_cursor_chat_holds_its_worktree_and_an_archived_one_does_not() {
    let mut f = fx();
    let (open, applied, archived, window, empty) = (f.add("cu-open"), f.add("cu-applied"), f.add("cu-done"), f.add("cu-window"), f.add("cu-empty"));
    let home = f.tmp.path().join("cursor");
    let at = |k: &str, p: &Path| format!("{{\"{k}\":{{\"worktreePath\":\"{}\",\"branchName\":\"x\"}}}}", p.display());
    let head = |name: &str, wt: bool| format!("{{\"name\":\"{name}\",\"isWorktree\":{wt}}}");
    let within = |name: &str, p: &Path| format!("{{{name}\"isWorktree\":false,\"workspaceIdentifier\":{{\"uri\":{{\"fsPath\":\"{}\"}}}}}}", p.display());
    let rows = vec![
        ("a", at("gitWorktree", &open), head("Fix the parser", true), 0),
        ("b", at("reservedWorktree", &applied), head("Applied", false), 0),
        ("c", at("gitWorktree", &archived), head("Old task", true), 1),
        ("d", "{}".into(), within("\"name\":\"In its own window\",", &window), 0),
        // What Cursor opens by itself in every folder.
        ("e", "{}".into(), within("", &empty), 0),
    ];
    cursor_db(&home, &rows);
    f.cfg.chat_dir("cursor", home.clone());

    let r = f.scan();
    assert_eq!((r.scope.chat("cursor").unwrap().state.as_str(), r.scope.chat("cursor").unwrap().threads, r.scope.chat("cursor").unwrap().open), ("read", 5, 4));
    let w = find(&r, &open);
    assert!(!w.removable && w.wt().source == "cursor");
    assert!(w.why().iter().any(|b| b.contains("Fix the parser")), "{:?}", w.holdings);
    assert!(!find(&r, &applied).removable && !find(&r, &window).removable);
    // With no chat on it, the recency rule is all there is.
    for w in [find(&r, &archived), find(&r, &empty)] {
        assert!(w.removable, "{:?}", w.holdings);
    }

    // A chat in a worktree it doesn't name, and a list that can't be read: either may be about any.
    let mut lost = rows.clone();
    lost.push(("f", "{}".into(), head("Somewhere", true), 0));
    cursor_db(&home, &lost);
    let r = f.scan();
    assert!(r.scope.chat("cursor").unwrap().state == "unreadable" && !find(&r, &archived).removable);
    fs::write(home.join("User/globalStorage/state.vscdb"), "not a database").unwrap();
    let r = f.scan();
    assert!(r.scope.chat("cursor").unwrap().state == "unreadable" && !find(&r, &archived).removable);
}

/// An older Cursor kept its chats without the list sparekit reads. Chats it can't place may
/// work anywhere; a Cursor with no chat at all says nothing.
#[test]
fn chats_of_a_cursor_sparekit_does_not_read_keep_every_worktree() {
    let mut f = fx();
    let wt = f.add("cu-old");
    let home = f.tmp.path().join("cursor");
    let dir = home.join("User/globalStorage");
    fs::create_dir_all(&dir).unwrap();
    let run_sql = |s: &str| {
        run_sql(dir.join("state.vscdb"), s);
    };
    run_sql("create table cursorDiskKV (key text unique on conflict replace, value blob);");
    f.cfg.chat_dir("cursor", home);
    let r = f.scan();
    assert_eq!(r.scope.chat("cursor").unwrap().state, "read");
    assert!(find(&r, &wt).removable, "{:?}", find(&r, &wt).holdings);

    run_sql("insert into cursorDiskKV values ('composerData:a', cast('{}' as blob));");
    let r = f.scan();
    assert_eq!(r.scope.chat("cursor").unwrap().state, "unreadable");
    assert!(!find(&r, &wt).removable);
}

#[test]
fn everyone_who_depends_on_a_worktree_is_named_and_done_is_told_from_working() {
    let mut f = fx();
    let wt = f.add("shared");
    let codex = f.tmp.path().join("codex");
    fs::create_dir_all(&codex).unwrap();
    let sql = format!(
        "create table threads (id text primary key, cwd text not null, title text not null, \
         updated_at integer not null, archived integer not null default 0);\
         insert into threads values ('t0', '{}', 'Port the parser', strftime('%s','now') - 3*86400, 0);",
        wt.display()
    );
    run_sql(codex.join("state_5.sqlite"), sql);
    f.cfg.chat_dir("codex", codex);
    f.cfg.check_processes = true;
    let mut child = Command::new("sleep").arg("30").current_dir(&wt).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let r = f.scan();
    child.kill().ok();
    child.wait().ok();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert!(!w.removable);
    let proc = w.users.iter().find(|h| h.pid == Some(child.id() as i32)).expect("the process is a holder");
    assert_eq!((proc.what.as_str(), proc.state.as_str()), ("process", "working"));
    let thread = w.users.iter().find(|h| h.who == "Codex").expect("the thread is a holder");
    assert_eq!((thread.state.as_str(), thread.days, thread.detail.as_deref()), ("quiet", Some(3), Some("Port the parser")));
    assert_eq!(w.users[0].state, "working", "working ones first: {:?}", w.users);
    let text = r.explain_id(&w.id).unwrap();
    assert!(text.contains("depends on it:") && text.contains("Port the parser"), "{text}");
}

/// A program can run from a worktree, or hold its files, and stand somewhere else.
#[test]
fn a_file_of_the_worktree_open_elsewhere_blocks_removal() {
    let f = fx();
    let wt = f.add("served");
    let file = fs::File::open(wt.join(".git")).unwrap();
    let mut child = Command::new("sleep").arg("60").current_dir("/").stdin(file).spawn().unwrap();
    let r = f.scan();
    child.kill().unwrap();
    child.wait().unwrap();
    let w = find(&r, &wt);
    assert!(!w.removable);
    assert_eq!(w.wt().in_use[0].kind, "open-file");
    assert!(w.why()[0].contains("has files in it open"), "{:?}", w.holdings);
    assert!(find(&f.scan(), &wt).removable);
}

#[test]
fn a_desktop_session_file_that_cannot_be_read_keeps_its_worktree() {
    let mut f = fx();
    let wt = f.add("held");
    desktop(&mut f, 2, &wt, true);
    assert!(find(&f.scan(), &wt).removable);
    fs::write(f.tmp.path().join("desktop/claude-code-sessions/acct/org/local_s1.json"), "{").unwrap();
    let r = f.scan();
    let w = find(&r, &wt);
    assert!(!w.removable);
    assert_eq!(w.wt().kept_by[0].code, "wt_session_unread");
    assert_eq!(w.outcome, "missing");
}

#[test]
fn a_repo_inside_a_build_folder_keeps_the_worktree() {
    let f = fx();
    let wt = f.add("nested");
    fs::create_dir_all(wt.join("node_modules/fork")).unwrap();
    git(&wt.join("node_modules/fork"), &["init", "-q"]);
    let r = f.scan();
    assert_eq!(find(&r, &wt).wt().kept_by[0].code, "wt_nested_repo");
    assert!(!find(&r, &wt).removable);
}

/// A tool sparekit doesn't know says it uses a folder: `claims/*.json` in the state folder.
fn claim(f: &Fx, name: &str, text: &str) {
    let d = f.cfg.state_dir.join("claims");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join(name), text).unwrap();
}

#[test]
fn a_claim_from_outside_keeps_the_worktree_and_only_that_one() {
    let f = fx();
    let (mine, other) = (f.add("claimed"), f.add("free"));
    claim(&f, "job.json", &format!(r#"{{"v":1,"by":"night-job","paths":["{}"]}}"#, mine.display()));
    let r = f.scan();
    let w = find(&r, &mine);
    assert!(!w.removable);
    assert!(w.why().iter().any(|b| b.contains("night-job says it is using")), "{:?}", w.holdings);
    assert!(find(&r, &other).removable, "{:?}", find(&r, &other).holdings);
    assert_eq!((r.scope.claims.active, r.scope.claims.unread), (1, 0));

    // Its time passes, and nothing else changed: the worktree is free again.
    claim(&f, "job.json", &format!(r#"{{"v":1,"by":"night-job","paths":["{}"],"until":1}}"#, mine.display()));
    assert!(find(&f.scan(), &mine).removable);
}

#[test]
fn a_claim_made_after_the_scan_stops_the_removal() {
    let f = fx();
    let wt = f.add("late");
    let r = f.scan();
    let w = find(&r, &wt);
    assert!(w.removable, "{:?}", w.holdings);
    claim(&f, "job.json", &format!(r#"{{"v":1,"by":"night-job","paths":["{}"]}}"#, wt.display()));
    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused", "{:?}", rep.results[0]);
    assert!(wt.exists());
}

#[test]
fn a_claim_that_cant_be_read_keeps_every_worktree() {
    let f = fx();
    let wt = f.add("any");
    claim(&f, "broken.json", "{ half a file");
    let r = f.scan();
    let w = find(&r, &wt);
    assert!(!w.removable && w.holdings.iter().any(|b| b.code == "unread_claim"), "{:?}", w.holdings);
    assert_eq!(w.outcome, "missing", "something wasn't read: it isn't said to be in use");
    assert!(r.notes.iter().any(|n| n.contains("broken.json")));
}

/// The evidence set: every question asked before a worktree may go.
fn check<'a>(w: &'a Worktree, q: &str, who: &str) -> &'a sparekit_core::Answer {
    w.evidence.iter().find(|c| c.q == q && c.who == who).unwrap_or_else(|| panic!("no {q} {who}: {:?}", w.evidence))
}

#[test]
fn every_session_that_holds_a_worktree_is_in_its_evidence_not_only_the_last() {
    let mut f = fx();
    let wt = f.add("two");
    desktop(&mut f, 2, &wt, false);
    let codex = f.tmp.path().join("codex");
    codex_db(&codex, &[(&wt, "Write the tests", 0)]);
    f.cfg.chat_dir("codex", codex);
    let r = f.scan();
    let w = find(&r, &wt);
    // `held` names the one that worked last; the evidence names both.
    assert_eq!(w.wt().held.as_ref().map(|h| h.by.as_str()), Some("codex"));
    let desk = check(w, "desktop", "Claude desktop app");
    assert!(desk.state == "read" && desk.found.iter().any(|x| x.args.get("s").is_some_and(|s| s == "Fix the parser")), "{desk:?}");
    let cx = check(w, "chat", "Codex");
    assert!(cx.found.iter().any(|x| x.args.get("s").is_some_and(|s| s == "Write the tests")), "{cx:?}");
    assert!(!w.removable);
    let text = sparekit_core::explain(w);
    assert!(text.contains("Fix the parser") && text.contains("Write the tests"), "{text}");
}

#[test]
fn a_worktree_that_may_go_answered_every_question_with_nothing() {
    let f = fx();
    let wt = f.add("clear");
    let r = f.scan();
    let w = find(&r, &wt);
    assert!(w.removable, "{:?}", w.holdings);
    for q in ["changes", "processes", "sessions", "desktop", "claims", "keep", "recent", "git", "files"] {
        assert!(w.evidence.iter().any(|c| c.q == q), "{q} wasn't asked");
    }
    assert!(w.evidence.iter().all(|c| c.clear()), "{:?}", w.evidence);
    assert!(w.evidence.iter().any(|c| c.q == "files" && c.state == "read"), "what removing it deletes was read");
}

#[test]
fn an_unread_list_shows_as_unread_in_the_evidence_of_every_worktree() {
    let mut f = fx();
    let (a, b) = (f.add("ev-a"), f.add("ev-b"));
    let codex = f.tmp.path().join("codex");
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("state_5.sqlite"), "not a database").unwrap();
    f.cfg.chat_dir("codex", codex);
    let r = f.scan();
    for p in [&a, &b] {
        let w = find(&r, p);
        assert_eq!(check(w, "chat", "Codex").state, "unread");
        assert!(!w.removable);
        // Nothing else was looked into once it was kept: that is said, not taken for "nothing".
        assert_eq!(check(w, "files", "").state, "skipped");
    }
}

/// On a system where only some kinds are removed, a worktree is shown with the reason,
/// and stays: also when the scan that offered it was made before.
#[test]
fn a_kind_not_tried_on_this_system_is_shown_and_stays() {
    let mut f = fx();
    let wt = f.add("feat");
    commit(&wt, "a.txt", "a\n");
    git(&f.repo, &["merge", "-q", "--ff-only", "feat"]);
    let offered = f.scan();
    let id = find(&offered, &wt).id.clone();
    assert!(find(&offered, &wt).removable);

    f.cfg.only_kinds = vec!["build-dir".into()];
    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused", "{:?}", rep.results[0]);
    assert!(wt.exists());

    let r = f.scan();
    let w = find(&r, &wt);
    assert!(!w.removable);
    assert!(w.holdings.iter().any(|b| b.code == "not_here"), "{:?}", w.holdings);
    assert_eq!(r.totals.removable_count, 0);
}
