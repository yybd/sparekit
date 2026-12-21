//! The cases from the review of 2026-12-16, kept as tests. Each builds its own throwaway
//! repo and state folder in a temp dir. No real repo is touched.
//!
//! Unix only until stage 9.3 opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

use sparekit_core::{remove, remove_approved, removed, restore, scan, Config, ScanReport};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    root: PathBuf,
    repo: PathBuf,
    cfg: Config,
}

fn git(dir: &Path, args: &[&str]) {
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
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn commit(dir: &Path, file: &str, text: &str) {
    fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", "edit"]);
}

fn fx(ignore: &str) -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let root = base.join("root");
    let repo = root.join("proj");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    commit(&repo, ".gitignore", ignore);
    let cfg = Config::isolated(base.join("state"));
    Fx { _tmp: tmp, root, repo, cfg }
}

impl Fx {
    fn add(&self, name: &str) -> PathBuf {
        let p = self.repo.join(".claude/worktrees").join(name);
        git(&self.repo, &["worktree", "add", "-q", "-b", name, p.to_str().unwrap()]);
        p
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, std::slice::from_ref(&self.root)).unwrap()
    }
    fn id(&self, p: &Path) -> String {
        self.scan().worktrees.iter().find(|w| w.dir() == p).expect("in the scan").id.clone()
    }
    fn log(&self) -> PathBuf {
        self.cfg.state_dir.join("log.jsonl")
    }
}

/// An id is short, and two things can share one. Asking for it then removes neither.
#[test]
fn an_id_two_things_share_removes_neither() {
    let f = fx("node_modules/\n");
    let (a, b) = (f.add("one"), f.add("two"));
    let id = f.id(&a);
    let file = f.cfg.state_dir.join("last-scan.json");
    let mut scan: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    for w in scan["worktrees"].as_array_mut().unwrap() {
        w["id"] = id.clone().into();
    }
    fs::write(&file, scan.to_string()).unwrap();
    let r = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    assert_eq!(r.results[0].outcome, "refused");
    assert!(r.results[0].reason.as_deref().unwrap().contains("more than one"), "{:?}", r.results[0].reason);
    assert!(a.exists() && b.exists());
    assert_eq!(id.len(), 12);
}

/// A state folder can sit on a home two computers share, and can outlive an update.
#[test]
fn a_scan_of_another_computer_or_another_version_removes_nothing() {
    let f = fx("node_modules/\n");
    let wt = f.add("here");
    let id = f.id(&wt);
    let file = f.cfg.state_dir.join("last-scan.json");
    let scan: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let with = |key: &str, value: serde_json::Value| {
        let mut s = scan.clone();
        match value {
            serde_json::Value::Null => drop(s.as_object_mut().unwrap().remove(key)),
            v => s[key] = v,
        }
        fs::write(&file, s.to_string()).unwrap();
        remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap_err()
    };
    assert!(with("machine", "0000000000000000".into()).contains("another computer"));
    assert!(with("machine", serde_json::Value::Null).contains("couldn't tell"));
    assert!(with("version", 1.into()).contains("another version"));
    assert!(wt.exists());
    fs::write(&file, scan.to_string()).unwrap();
    assert_eq!(remove(&f.cfg, std::slice::from_ref(&id), true, "test").unwrap().results[0].outcome, "would-remove");
}

/// git can delete the folder and then fail on its own record of the worktree. An error
/// from it is not word that the files are still there: the copy made first is kept.
#[test]
fn a_removal_git_fails_half_way_through_loses_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("node_modules/\n.env\n");
    let wt = f.add("half");
    fs::write(wt.join(".env"), "KEY=only-copy\n").unwrap();
    let id = f.id(&wt);
    let record = f.repo.join(".git/worktrees/half");
    let mode = fs::metadata(&record).unwrap().permissions();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o555)).unwrap();
    let r = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    fs::set_permissions(&record, mode).unwrap();
    let res = &r.results[0];
    eprintln!("half way: {} {:?}, folder there: {}", res.outcome, res.reason, wt.exists());
    if res.outcome == "removed" && res.reason.is_none() {
        return; // This git removed it whole.
    }
    if !wt.join(".env").exists() {
        assert!(res.saved.as_ref().is_some_and(|d| d.join(".env").exists()), "the copy is gone: {res:?}");
        assert_eq!(res.outcome, "removed", "{res:?}");
        let back = restore(&f.cfg, std::slice::from_ref(&id), "test").unwrap();
        assert!(back[0].outcome.starts_with("restored"), "{:?}", back[0]);
    }
    assert_eq!(fs::read_to_string(wt.join(".env")).unwrap(), "KEY=only-copy\n");
}

// Finding 3: a scan between the preview and the answer must not move the approval.

#[test]
fn an_approval_holds_only_for_what_was_shown() {
    let f = fx("node_modules/\n");
    let wt = f.add("shown");
    let id = f.id(&wt);
    let preview = remove(&f.cfg, std::slice::from_ref(&id), true, "test").unwrap();
    assert_eq!(preview.results[0].outcome, "would-remove");
    let token = preview.results[0].token.clone().expect("a dry run gives a token");

    // The worktree moves on, and a new scan makes that the state `remove` compares with.
    commit(&wt, "later.txt", "later\n");
    f.scan();
    let plain = remove(&f.cfg, std::slice::from_ref(&id), true, "test").unwrap();
    assert_eq!(plain.results[0].outcome, "would-remove", "the new scan alone would allow it");

    let rep = remove_approved(&f.cfg, &[(id.clone(), token)], "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_deref().unwrap().contains("changed since you were asked"));
    assert!(wt.exists());

    // Asked again about what is there now, it goes.
    let token = plain.results[0].token.clone().unwrap();
    let rep = remove_approved(&f.cfg, &[(id, token)], "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
}

#[test]
fn an_approval_does_not_cover_a_file_that_appeared_later() {
    let f = fx("node_modules/\n.env\n");
    let wt = f.add("env-later");
    let id = f.id(&wt);
    let token = remove(&f.cfg, std::slice::from_ref(&id), true, "test").unwrap().results[0].token.clone().unwrap();
    fs::write(wt.join(".env"), "TOKEN=x\n").unwrap();
    f.scan();
    let rep = remove_approved(&f.cfg, &[(id, token)], "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused", "the user wasn't told about .env");
    assert!(wt.join(".env").is_file());
}

#[test]
fn a_made_up_token_removes_nothing() {
    let f = fx("node_modules/\n");
    let wt = f.add("guess");
    let id = f.id(&wt);
    for t in ["", "0000000000000000"] {
        let rep = remove_approved(&f.cfg, &[(id.clone(), t.to_string())], "test").unwrap();
        assert_eq!(rep.results[0].outcome, "refused");
    }
    assert!(wt.exists());
}

// Finding 4: no line in the log, no removal.

#[test]
fn a_log_that_cannot_be_written_stops_the_removal() {
    let f = fx("node_modules/\n.env\n");
    let wt = f.add("nolog");
    fs::write(wt.join(".env"), "TOKEN=x\n").unwrap();
    let id = f.id(&wt);
    fs::create_dir_all(f.log()).unwrap(); // a folder where the log file should be

    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_deref().unwrap().contains("log can't be written"));
    assert!(wt.join(".env").is_file(), "nothing was removed");
    let saved = f.cfg.state_dir.join("saved");
    assert!(!saved.exists() || fs::read_dir(&saved).unwrap().next().is_none(), "no copy is left behind");
}

#[test]
fn a_removal_cut_off_before_its_result_was_logged_can_still_be_restored() {
    let f = fx("node_modules/\n.env\n");
    let wt = f.add("cut");
    fs::write(wt.join(".env"), "TOKEN=x\n").unwrap();
    let id = f.id(&wt);
    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);

    // As if sparekit died right after `git worktree remove`: only the first line is there.
    let log = fs::read_to_string(f.log()).unwrap();
    let first: Vec<&str> = log.lines().filter(|l| l.contains("\"outcome\":\"removing\"")).collect();
    assert_eq!(first.len(), 1, "the intent is written before the removal: {log}");
    fs::write(f.log(), format!("{}\n", first[0])).unwrap();

    let list = removed(&f.cfg).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].restorable && list[0].partly.is_none(), "{:?}", list[0]);
    let back = restore(&f.cfg, std::slice::from_ref(&id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert_eq!(fs::read_to_string(wt.join(".env")).unwrap(), "TOKEN=x\n");
    assert!(removed(&f.cfg).unwrap().is_empty());
}

#[test]
fn an_intent_whose_worktree_is_still_there_is_not_a_removal() {
    let f = fx("node_modules/\n");
    let wt = f.add("stayed");
    let id = f.id(&wt);
    let line = serde_json::json!({
        "op": "x-1", "time": "2026-01-01T00:00:00Z", "id": id, "kind": "worktree",
        "outcome": "removing", "path": wt, "repo": f.repo, "branch": "stayed",
    });
    fs::create_dir_all(&f.cfg.state_dir).unwrap();
    fs::write(f.log(), format!("{line}\n")).unwrap();
    assert!(removed(&f.cfg).unwrap().is_empty());
}

// Finding 5: restore never says "restored" when the copied-out files didn't come back.

#[test]
fn restore_says_so_when_the_copy_is_gone() {
    let f = fx("node_modules/\n.env\n");
    let wt = f.add("lost");
    fs::write(wt.join(".env"), "TOKEN=x\n").unwrap();
    let id = f.id(&wt);
    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    let saved = rep.results[0].saved.clone().expect("a copy");
    fs::rename(&saved, saved.with_extension("moved")).unwrap();

    let list = removed(&f.cfg).unwrap();
    assert!(list[0].restorable);
    assert!(list[0].partly.as_deref().unwrap().contains("is gone"), "{:?}", list[0].partly);

    let back = restore(&f.cfg, std::slice::from_ref(&id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored-partly");
    assert!(back[0].reason.as_deref().unwrap().contains("don't come back"));
    assert!(wt.join(".gitignore").is_file() && !wt.join(".env").exists());
}

#[test]
fn restore_says_so_when_part_of_the_copy_is_gone() {
    let f = fx("node_modules/\n.env\nlocal/\n");
    let wt = f.add("short");
    fs::write(wt.join(".env"), "TOKEN=x\n").unwrap();
    fs::create_dir_all(wt.join("local")).unwrap();
    fs::write(wt.join("local/a.txt"), "a\n").unwrap();
    fs::write(wt.join("local/b.txt"), "b\n").unwrap();
    let id = f.id(&wt);
    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    let saved = rep.results[0].saved.clone().unwrap();
    fs::remove_file(saved.join("local/b.txt")).unwrap();

    let back = restore(&f.cfg, std::slice::from_ref(&id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored-partly");
    assert!(back[0].reason.as_deref().unwrap().contains("only 2 of the 3"), "{:?}", back[0].reason);
    assert!(wt.join("local/a.txt").is_file() && !wt.join("local/b.txt").exists());
}

// Finding 1: a folder's name doesn't prove that a build brings back what is in it.

#[test]
fn a_local_file_in_a_build_folder_is_copied_out_and_comes_back() {
    let f = fx("build/\n");
    let wt = f.add("buildenv");
    fs::create_dir_all(wt.join("build/obj")).unwrap();
    fs::write(wt.join("build/.env"), "TOKEN=x\n").unwrap();
    fs::write(wt.join("build/obj/main.o"), "o").unwrap();

    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert_eq!(w.wt().ignored_other, vec!["build/.env".to_string()]);
    assert!(w.removable && w.wt().keeps_copy, "{:?}", w.holdings);

    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    let saved = rep.results[0].saved.clone().expect("a copy");
    assert_eq!(fs::read_to_string(saved.join("build/.env")).unwrap(), "TOKEN=x\n");
    assert!(!saved.join("build/obj").exists(), "build output isn't copied");

    // The receipt: each claim was looked at after the fact.
    let ok = |cs: &[sparekit_core::proof::Check]| cs.iter().map(|c| (c.code.clone(), c.ok)).collect::<Vec<_>>();
    assert_eq!(
        ok(&rep.results[0].checks),
        [("gone".to_string(), true), ("commit_kept".into(), true), ("branch_kept".into(), true), ("copied".into(), true)]
    );

    let back = restore(&f.cfg, std::slice::from_ref(&w.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert_eq!(fs::read_to_string(wt.join("build/.env")).unwrap(), "TOKEN=x\n");
    assert_eq!(
        ok(&back[0].checks),
        [("back".to_string(), true), ("commit_back".into(), true), ("branch_back".into(), true), ("files_back".into(), true)]
    );

    let h = sparekit_core::proof::history(&f.cfg).unwrap();
    assert_eq!(h.len(), 1);
    assert!(h[0].restored_at.is_some() && !h[0].restorable);
    assert_eq!(h[0].checks.len(), 4);
    assert_eq!(h[0].restored_checks.len(), 4);
}

#[test]
fn a_restore_onto_a_branch_that_moved_on_says_so() {
    let f = fx("node_modules/\n");
    let wt = f.add("moved");
    let id = f.id(&wt);
    let rep = remove(&f.cfg, std::slice::from_ref(&id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(sparekit_core::proof::history(&f.cfg).unwrap()[0].restorable);
    commit(&f.repo, "later.txt", "later");
    git(&f.repo, &["branch", "-f", "moved", "main"]);
    let back = restore(&f.cfg, std::slice::from_ref(&id), "test").unwrap();
    let c = back[0].checks.iter().find(|c| c.code == "commit_back").unwrap();
    assert!(!c.ok, "the branch is at another commit now, and the receipt must not say otherwise");
    assert!(sparekit_core::proof::en(c).contains("NOT as expected"));
    assert!(back[0].checks.iter().find(|c| c.code == "branch_back").unwrap().ok);
}

#[test]
fn a_build_folder_that_cannot_be_read_keeps_the_worktree() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("build/\n");
    let wt = f.add("closed");
    fs::create_dir_all(wt.join("build/shut")).unwrap();
    fs::write(wt.join("build/shut/x.o"), "o").unwrap();
    fs::write(wt.join("build/seen.o"), "o").unwrap(); // git lists a folder only if it sees a file in it
    fs::set_permissions(wt.join("build/shut"), fs::Permissions::from_mode(0o000)).unwrap();
    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap().clone();
    fs::set_permissions(wt.join("build/shut"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!w.removable, "{:?} {:?} {:?}", w.holdings, w.wt().ignored_other, w.errors);
    assert!(w.why().iter().any(|b| b.contains("couldn't read all of")), "{:?}", w.holdings);
}

// Finding 2: a record of sessions that is there and can't be read keeps every worktree.

#[test]
fn an_unknown_registry_version_keeps_the_worktree_however_old() {
    let mut f = fx("node_modules/\n");
    let wt = f.add("unknown");
    let desktop = f.root.parent().unwrap().join("desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::write(desktop.join("git-worktrees.json"), r#"{"schemaVersion": 99, "worktrees": {}}"#).unwrap();
    f.cfg.claude_desktop_dir = Some(desktop.clone());

    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert!(!w.removable);
    assert!(w.why().iter().any(|b| b.contains("format sparekit doesn't read")), "{:?}", w.holdings);
    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(wt.exists());

    // Broken JSON is the same; no registry at all is a machine without the app.
    fs::write(desktop.join("git-worktrees.json"), "{").unwrap();
    assert!(!f.scan().worktrees[0].removable);
    fs::remove_file(desktop.join("git-worktrees.json")).unwrap();
    let r = f.scan();
    assert!(r.worktrees[0].removable, "{:?}", r.worktrees[0].holdings);
}

// A build folder with a tracked file in it: git then lists its ignored files one by one.

fn mixed(ignored: &str) -> (Fx, PathBuf) {
    let f = fx(&format!("build/{ignored}\n"));
    fs::create_dir_all(f.repo.join("build")).unwrap();
    commit(&f.repo, "build/README", "kept in git\n");
    let wt = f.add("mixed");
    (f, wt)
}

#[test]
fn a_local_file_ignored_on_its_own_in_a_build_folder_is_copied_out() {
    let (f, wt) = mixed(".env");
    fs::write(wt.join("build/.env"), "TOKEN=x\n").unwrap();
    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert_eq!(w.wt().ignored_other, vec!["build/.env".to_string()], "{:?}", w.holdings);
    let rep = remove(&f.cfg, std::slice::from_ref(&w.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    let saved = rep.results[0].saved.clone().expect("a copy");
    assert_eq!(fs::read_to_string(saved.join("build/.env")).unwrap(), "TOKEN=x\n");
}

#[test]
fn a_package_ignored_on_its_own_in_a_build_folder_keeps_the_worktree() {
    let (f, wt) = mixed("release.pkg");
    fs::write(wt.join("build/release.pkg"), "signed").unwrap();
    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert!(!w.removable, "a rebuild doesn't bring back that package");
    assert!(w.why().iter().any(|b| b.contains("release.pkg")), "{:?}", w.holdings);
}

#[test]
fn any_other_file_ignored_on_its_own_in_a_build_folder_is_copied_out() {
    let (f, wt) = mixed("notes.txt");
    fs::write(wt.join("build/notes.txt"), "mine\n").unwrap();
    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert_eq!(w.wt().ignored_other, vec!["build/notes.txt".to_string()]);
}

#[test]
fn a_registry_that_is_there_and_cannot_be_opened_keeps_the_worktree() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = fx("node_modules/\n");
    let wt = f.add("denied");
    let desktop = f.root.parent().unwrap().join("desktop");
    fs::create_dir_all(&desktop).unwrap();
    let reg = desktop.join("git-worktrees.json");
    fs::write(&reg, r#"{"schemaVersion": 2, "worktrees": {}}"#).unwrap();
    fs::set_permissions(&reg, fs::Permissions::from_mode(0o000)).unwrap();
    f.cfg.claude_desktop_dir = Some(desktop);
    let r = f.scan();
    fs::set_permissions(&reg, fs::Permissions::from_mode(0o644)).unwrap();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert_ne!(r.scope.desktop.state, "absent");
    assert!(!w.removable, "{:?}", w.holdings);
}

// The user's own rules.

#[test]
fn a_path_the_user_always_keeps_is_never_offered() {
    let mut f = fx("node_modules/\n");
    let wt = f.add("mine");
    let id = f.id(&wt);
    f.cfg.keep = vec![f.repo.clone()];
    let r = f.scan();
    let w = r.worktrees.iter().find(|w| w.dir() == wt).unwrap();
    assert!(!w.removable);
    assert_eq!(w.wt().kept_by[0].code, "kept_by_you");
    assert!(w.why().iter().any(|b| b.contains("your settings always keep")), "{:?}", w.holdings);
    assert_eq!(r.keep, vec![f.repo.clone()]);
    let rep = remove(&f.cfg, &[id], false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(wt.exists());
}

#[test]
fn a_name_the_user_added_is_copied_out_of_a_build_folder() {
    let mut f = fx("build/\n");
    let wt = f.add("names");
    fs::create_dir_all(wt.join("build")).unwrap();
    fs::write(wt.join("build/app.sqlite"), "rows").unwrap();
    fs::write(wt.join("build/main.o"), "o").unwrap();
    assert!(f.scan().worktrees[0].wt().ignored_other.is_empty(), "not known by default");
    f.cfg.local_files = vec!["*.sqlite".into()];
    assert_eq!(f.scan().worktrees[0].wt().ignored_other, vec!["build/app.sqlite".to_string()]);
}

#[test]
fn settings_that_cannot_be_read_stop_every_removal() {
    let mut f = fx("node_modules/\n");
    let wt = f.add("unsure");
    let id = f.id(&wt);
    f.cfg.settings_error = Some("settings.json couldn't be read".into());
    let err = remove(&f.cfg, &[id], false, "test").unwrap_err();
    assert!(err.contains("settings can't be read"), "{err}");
    assert!(wt.exists());
    assert!(f.scan().settings_error.is_some(), "the scan says so too");
}

#[test]
fn a_model_read_three_weeks_ago_is_kept_by_its_own_longer_rule() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("whisper");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("large.pt");
    fs::write(&file, vec![0u8; 4096]).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(21 * 86_400);
    let f = fs::File::options().write(true).open(&file).unwrap();
    f.set_times(fs::FileTimes::new().set_accessed(old).set_modified(old)).unwrap();
    drop(f); // An open file keeps the model, rightly.
    let mut cfg = Config::isolated(t.path().join("state"));
    cfg.ai = true;
    cfg.recent_days = 7;
    cfg.model_dirs = vec![("Whisper".into(), dir.clone())];
    let root = t.path().join("code");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(t.path().join("trash")).unwrap();
    cfg.trash_dir = Some(t.path().join("trash"));
    cfg.min_build_bytes = 1;
    let model = |cfg: &Config| {
        let r = scan(cfg, std::slice::from_ref(&root)).unwrap();
        r.items.iter().find(|i| i.kind == "ai-model").cloned().unwrap_or_else(|| panic!("{:?} {:?}", r.items, r.scope))
    };
    assert!(model(&cfg).removable, "seven days alone would offer it: {:?}", model(&cfg).holdings);
    cfg.model_idle_days = 30;
    let m = model(&cfg);
    assert!(!m.removable);
    assert_eq!(m.holdings[0].code, "model_recent");
    assert_eq!(m.holdings[0].args["limit"], "30");
}
