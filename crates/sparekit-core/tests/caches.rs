//! Build output and caches. Every test builds its own repos, a fake Xcode folder, a fake
//! Trash and fake package caches in a temp dir. Nothing real is touched.
//!
//! Unix only until stage 9.4 (kinds that come back by themselves) opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

use sparekit_core::{remove, scan, Config, Resource, ScanReport};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    root: PathBuf,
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

/// Set mtimes to 2020, so the recency rules see them as old.
fn age(paths: &[PathBuf]) {
    for p in paths {
        let out = Command::new("touch").args(["-h", "-t", "202001010000"]).arg(p).output().unwrap();
        assert!(out.status.success());
    }
}

fn age_all(dir: &Path) {
    let out = Command::new("find").arg(dir).args(["-exec", "touch", "-h", "-t", "202001010000", "{}", "+"]).output().unwrap();
    assert!(out.status.success());
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let root = base.join("root");
    for d in ["root", "trash", "xcode/DerivedData", "xcode/iOS DeviceSupport", "caches/npm"] {
        fs::create_dir_all(base.join(d)).unwrap();
    }
    fs::write(base.join("caches/npm/blob"), vec![1u8; 4096]).unwrap();
    let mut cfg = Config::isolated(base.join("state"));
    cfg.caches = true;
    cfg.xcode_dir = Some(base.join("xcode"));
    cfg.trash_dir = Some(base.join("trash"));
    cfg.min_build_bytes = 1;
    cfg.recent_days = 7;
    cfg.tool_days = 7;
    cfg.cache_dirs = vec![("npm".into(), base.join("caches/npm"), "npm cache clean --force".into())];
    Fx { _tmp: tmp, base, root, cfg }
}

impl Fx {
    /// A repo with an ignored `node_modules` holding one file.
    fn repo(&self, name: &str) -> PathBuf {
        let r = self.root.join(name);
        fs::create_dir_all(r.join("node_modules/pkg")).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        fs::write(r.join(".gitignore"), "node_modules/\n").unwrap();
        fs::write(r.join("README"), "hi\n").unwrap();
        git(&r, &["add", "."]);
        git(&r, &["commit", "-qm", "init"]);
        fs::write(r.join("node_modules/pkg/index.js"), vec![b'x'; 8192]).unwrap();
        r
    }
    fn age_repo(&self, r: &Path) {
        age(&[r.join(".git/index"), r.join(".git/HEAD"), r.join(".git/logs/HEAD")]);
        for d in ["node_modules", "target"].iter().map(|d| r.join(d)).filter(|d| d.is_dir()) {
            age_all(&d);
        }
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, std::slice::from_ref(&self.root)).expect("scan")
    }
    fn item<'a>(&self, r: &'a ScanReport, kind: &str, path: &Path) -> &'a Resource {
        r.items
            .iter()
            .find(|i| i.kind == kind && i.path.as_deref() == Some(path))
            .unwrap_or_else(|| panic!("no {kind} at {}: {:#?}", path.display(), r.items))
    }
}

fn codes(i: &Resource) -> Vec<&str> {
    i.holdings.iter().map(|f| f.code.as_str()).collect()
}

#[test]
fn build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back() {
    let fx = fx();
    let r = fx.repo("old");
    fx.age_repo(&r);
    let s = fx.scan();
    let nm = r.join("node_modules");
    let it = fx.item(&s, "build-dir", &nm);
    assert!(it.removable, "{:?}", it.holdings);
    assert_eq!(it.name, "old/node_modules");
    assert_eq!(it.comes_back.code, "cb_build");
    assert!(it.comes_back.args["how"].contains("npm"));

    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    let checks: Vec<(&str, bool)> = rep.results[0].checks.iter().map(|c| (c.code.as_str(), c.ok)).collect();
    assert_eq!(checks, [("gone", true), ("files_same", true)], "git must see the repo as before");
    assert!(!nm.exists());
    assert!(fx.base.join("trash/node_modules/pkg/index.js").is_file());
    assert!(r.join("README").is_file(), "only the build folder goes");
    // What emptying the Trash would give back, until it is emptied or the folder comes back.
    let in_trash = || sparekit_core::proof::history(&fx.cfg).unwrap()[0].in_trash_bytes;
    assert_eq!(in_trash(), it.frees_bytes);
    assert!(in_trash().unwrap() > 0);
    let aside = fx.base.join("aside");
    fs::rename(fx.base.join("trash/node_modules"), &aside).unwrap();
    assert_eq!(in_trash(), None);
    fs::rename(&aside, fx.base.join("trash/node_modules")).unwrap();

    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(back[0].checks.iter().all(|c| c.ok) && back[0].checks[0].code == "moved_back", "{:?}", back[0].checks);
    assert!(nm.join("pkg/index.js").is_file());
    assert_eq!(in_trash(), None);
}

#[test]
fn build_folder_of_a_repo_worked_on_recently_is_kept() {
    let fx = fx();
    let r = fx.repo("fresh");
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("node_modules"));
    assert!(!it.removable);
    assert_eq!(codes(it), ["repo_recent"]);
    assert!(it.size_bytes.unwrap_or(0) > 0, "listed with its size");
    assert_eq!(s.scope.sources.iter().find(|x| x.code == "s_build").expect("the build folders source").args["r"], "1");
    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(r.join("node_modules/pkg/index.js").is_file());
}

#[test]
fn a_build_named_folder_that_git_tracks_is_kept() {
    let fx = fx();
    let r = fx.repo("tracked");
    fs::create_dir_all(r.join("build")).unwrap();
    fs::write(r.join("build/script.sh"), "echo\n").unwrap();
    git(&r, &["add", "build/script.sh"]);
    git(&r, &["commit", "-qm", "build script"]);
    fx.age_repo(&r);
    age(&[r.join("build")]);
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("build"));
    assert!(!it.removable);
    assert!(codes(it).contains(&"not_ignored") && codes(it).contains(&"tracked_files"), "{:?}", codes(it));
}

#[test]
fn a_repo_worked_on_after_the_scan_keeps_its_build_folder() {
    let fx = fx();
    let r = fx.repo("woken");
    fx.age_repo(&r);
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("node_modules")).clone();
    assert!(it.removable);
    fs::write(r.join("README"), "changed\n").unwrap();
    git(&r, &["commit", "-qam", "work"]);
    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(r.join("node_modules/pkg/index.js").is_file());
}

/// A repo with an ignored `target`, holding `file`.
fn with_target(fx: &Fx, name: &str, file: &str) -> PathBuf {
    let r = fx.repo(name);
    fs::write(r.join(".gitignore"), "node_modules/\ntarget/\n").unwrap();
    git(&r, &["commit", "-qam", "ignore"]);
    let f = r.join("target").join(file);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, "signed").unwrap();
    fx.age_repo(&r);
    r
}

/// What a person put in a build folder, and a build made lately without touching git.
#[test]
fn a_repos_build_folder_is_judged_by_what_is_in_it_and_by_its_own_use() {
    let mut fx = fx();
    let cases = [("env", "release/.env"), ("cert", "conf/signing.p12"), ("mine", "notes.local")];
    let repos: Vec<PathBuf> = cases.iter().map(|(n, f)| with_target(&fx, n, f)).collect();
    let nested = with_target(&fx, "nested", "vendor/x");
    git(&nested.join("target/vendor"), &["init", "-q"]);
    fx.age_repo(&nested);
    let built = with_target(&fx, "built", "debug/app");
    fs::write(built.join("target/debug/app"), "a new build").unwrap();
    fx.cfg.local_files = vec!["*.local".into()];
    let s = fx.scan();
    for r in &repos {
        let it = fx.item(&s, "build-dir", &r.join("target"));
        assert_eq!(codes(it), ["build_local_files"], "{}", it.name);
        assert_eq!(it.outcome, "protected", "a file kept only there is work");
        assert!(fx.remove(&it.id).reason.unwrap().contains("no build makes"));
    }
    assert_eq!(codes(fx.item(&s, "build-dir", &nested.join("target"))), ["nested_repo"]);
    assert_eq!(codes(fx.item(&s, "build-dir", &built.join("target"))), ["repo_recent"]);
}

#[test]
fn a_repos_build_folder_with_a_file_in_use_is_kept() {
    let mut fx = fx();
    fx.cfg.check_processes = true;
    let r = with_target(&fx, "server", "release/run.js");
    let file = fs::File::open(r.join("target/release/run.js")).unwrap();
    // It stands somewhere else entirely.
    let mut child = Command::new("sleep").arg("60").current_dir("/").stdin(file).spawn().unwrap();
    let s = fx.scan();
    child.kill().unwrap();
    child.wait().unwrap();
    let it = fx.item(&s, "build-dir", &r.join("target"));
    assert_eq!(codes(it), ["files_open"]);
    assert_eq!(it.holdings[0].args["command"], "sleep");
    assert!(fx.item(&s, "build-dir", &r.join("node_modules")).removable, "only the folder in use is kept");
}

#[test]
fn more_kinds_of_finished_packages_keep_a_build_folder() {
    let fx = fx();
    let kept = ["release/App.exe", "Release/App.app/Contents/_CodeSignature/x", "Release/App.dSYM/Contents/x", "release/app-1.2.zip"];
    let goes = ["Debug-iphoneos/App.app/_CodeSignature/x", "release/deps/a.exe", "release/assets.zip", "Release/Raw.app/Contents/x"];
    let a: Vec<PathBuf> = kept.iter().enumerate().map(|(i, f)| with_target(&fx, &format!("kept{i}"), f)).collect();
    let b: Vec<PathBuf> = goes.iter().enumerate().map(|(i, f)| with_target(&fx, &format!("goes{i}"), f)).collect();
    let s = fx.scan();
    for (r, f) in a.iter().zip(kept) {
        assert_eq!(codes(fx.item(&s, "build-dir", &r.join("target"))), ["release_files"], "{f}");
    }
    for (r, f) in b.iter().zip(goes) {
        assert!(fx.item(&s, "build-dir", &r.join("target")).removable, "{f}");
    }
}

/// The user's own paths: reached through a link, or deep inside what would go.
#[test]
fn always_keep_holds_through_links_and_for_a_path_inside_the_item() {
    let mut fx = fx();
    let r = with_target(&fx, "deep", "models/mine.bin");
    fx.cfg.keep = vec![r.join("target/models/mine.bin")];
    let s = fx.scan();
    let t = fx.item(&s, "build-dir", &r.join("target"));
    assert_eq!(codes(t), ["kept_by_you"]);
    assert!(fx.item(&s, "build-dir", &r.join("node_modules")).removable);

    let d = derived(&fx, "App-abc", Path::new("/nowhere/App.xcworkspace"));
    let link = fx.base.join("link");
    std::os::unix::fs::symlink(fx.base.join("xcode"), &link).unwrap();
    fx.cfg.xcode_dir = Some(link);
    fx.cfg.keep = vec![d];
    let s = fx.scan();
    let it = s.items.iter().find(|i| i.kind == "xcode-derived").unwrap();
    assert!(codes(it).contains(&"kept_by_you"), "{:?}", it.holdings);
}

/// sparekit died between the move and the line that says it worked.
#[test]
fn a_move_to_the_trash_cut_off_before_its_result_comes_back() {
    let fx = fx();
    let r = with_target(&fx, "cut", "release/x");
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("target")).clone();
    assert_eq!(fx.remove(&it.id).outcome, "removed");
    let log = fx.cfg.state_dir.join("log.jsonl");
    let first = fs::read_to_string(&log).unwrap().lines().find(|l| l.contains("\"removing\"")).unwrap().to_string();
    fs::write(&log, format!("{first}\n")).unwrap();
    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(r.join("target/release/x").is_file());
    // Nothing moved at all: then nothing was removed.
    fs::write(&log, format!("{first}\n")).unwrap();
    assert!(sparekit_core::removed(&fx.cfg).unwrap().is_empty());
}

#[test]
fn a_build_folder_with_a_finished_package_is_kept_and_names_it() {
    let fx = fx();
    let r = with_target(&fx, "shipped", "release/bundle/macos/App-1.0.pkg");
    let d = with_target(&fx, "debug", "debug/bundle/dmg/App.dmg");
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("target"));
    assert_eq!(codes(it), ["release_files"]);
    assert_eq!(it.holdings[0].args["names"], "App-1.0.pkg");
    assert!(sparekit_core::fact_en(&it.holdings[0]).contains("App-1.0.pkg"));
    assert!(fx.item(&s, "build-dir", &r.join("node_modules")).removable);
    assert!(fx.item(&s, "build-dir", &d.join("target")).removable, "a debug build isn't a release");
}

#[test]
fn a_package_made_after_the_scan_keeps_the_build_folder() {
    let fx = fx();
    let r = with_target(&fx, "late", "release/deps/x.rlib");
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &r.join("target")).clone();
    assert!(it.removable, "{:?}", it.holdings);
    fs::write(r.join("target/release/App.dmg"), "signed").unwrap();
    age_all(&r.join("target")); // As if it was copied there with its old date.
    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_deref().unwrap().contains("App.dmg"), "{:?}", rep.results[0].reason);
    assert!(r.join("target/release/App.dmg").is_file());
}

#[test]
fn small_build_folders_are_not_listed() {
    let mut fx = fx();
    fx.cfg.min_build_bytes = 10 * 1024 * 1024;
    let r = fx.repo("tiny");
    fx.age_repo(&r);
    let s = fx.scan();
    assert!(!s.items.iter().any(|i| i.kind == "build-dir"));
    assert_eq!(s.scope.sources.iter().find(|x| x.code == "s_build").expect("the build folders source").args["n"], "1");
}

fn derived(fx: &Fx, name: &str, workspace: &Path) -> PathBuf {
    let d = fx.base.join("xcode/DerivedData").join(name);
    fs::create_dir_all(d.join("Logs/Build")).unwrap();
    fs::write(
        d.join("info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>WorkspacePath</key><string>{}</string></dict></plist>\n",
            workspace.display()
        ),
    )
    .unwrap();
    d
}

/// Xcode is on macOS only.
#[cfg(target_os = "macos")]
#[test]
fn derived_data_used_recently_is_kept_and_an_old_one_is_removable() {
    let fx = fx();
    let ws = fx.base.join("App.xcodeproj");
    fs::create_dir_all(&ws).unwrap();
    let fresh = derived(&fx, "App-aaaa", &ws);
    let old = derived(&fx, "Gone-bbbb", &fx.base.join("Gone.xcodeproj"));
    age(&[old.join("Logs/Build"), old.join("info.plist"), old.clone()]);
    let s = fx.scan();
    let f = fx.item(&s, "xcode-derived", &fresh);
    assert_eq!(f.name, "App.xcodeproj");
    assert_eq!(codes(f), ["recent"]);
    let o = fx.item(&s, "xcode-derived", &old);
    assert!(o.removable, "{:?}", o.holdings);
    assert!(o.facts.iter().any(|x| x.code == "derived_orphan"), "{:?}", o.facts);
    let rep = remove(&fx.cfg, std::slice::from_ref(&o.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!old.exists() && fresh.exists());
}

/// Xcode is on macOS only.
#[cfg(target_os = "macos")]
#[test]
fn the_newest_device_support_is_kept() {
    let fx = fx();
    let ds = fx.base.join("xcode/iOS DeviceSupport");
    let a = ds.join("iPhone17,1 26.0 (23A1)");
    let b = ds.join("iPhone17,1 27.1 (24B5)");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    age(std::slice::from_ref(&a));
    Command::new("touch").args(["-t", "202101010000"]).arg(&b).output().unwrap();
    let s = fx.scan();
    assert!(fx.item(&s, "xcode-device-support", &a).removable);
    assert_eq!(codes(fx.item(&s, "xcode-device-support", &b)), ["newest_support"]);
}

#[test]
fn package_caches_are_shown_with_their_command_and_never_removed() {
    let fx = fx();
    let s = fx.scan();
    let c = fx.item(&s, "cache", &fx.base.join("caches/npm"));
    assert!(!c.removable);
    assert_eq!(codes(c), ["cache_report_only"]);
    assert_eq!(c.facts[0].args["cmd"], "npm cache clean --force");
    let rep = remove(&fx.cfg, std::slice::from_ref(&c.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(fx.base.join("caches/npm/blob").is_file());
}

#[test]
fn caches_off_finds_none() {
    let mut fx = fx();
    fx.cfg.caches = false;
    let r = fx.repo("off");
    fx.age_repo(&r);
    assert!(fx.scan().items.is_empty());
}

// ---------- Build folders inside worktrees ----------

impl Fx {
    /// A worktree of `repo` with an uncommitted file and an ignored `node_modules`, all old.
    fn worktree(&self, repo: &Path, name: &str) -> PathBuf {
        let w = repo.join(".claude/worktrees").join(name);
        git(repo, &["worktree", "add", "-q", "-b", name, w.to_str().unwrap()]);
        for d in ["node_modules/pkg", "app/node_modules/pkg"] {
            fs::create_dir_all(w.join(d)).unwrap();
            fs::write(w.join(d).join("index.js"), vec![b'x'; 8192]).unwrap();
        }
        fs::write(w.join("draft.txt"), "unsaved\n").unwrap();
        self.age_worktree(repo, &w);
        w
    }
    fn age_worktree(&self, repo: &Path, w: &Path) {
        let g = repo.join(".git/worktrees").join(w.file_name().unwrap());
        // Every entry of its reflog becomes one from 2020.
        let log = fs::read_to_string(g.join("logs/HEAD")).unwrap();
        let old: String = log
            .lines()
            .map(|l| {
                let (who, msg) = l.split_once('\t').unwrap_or((l, ""));
                let mut f: Vec<&str> = who.split(' ').collect();
                let n = f.len();
                f[n - 2] = "1577836800";
                format!("{}\t{msg}\n", f.join(" "))
            })
            .collect();
        fs::write(g.join("logs/HEAD"), old).unwrap();
        age(&[g.join("index"), g.join("HEAD"), g.join("logs/HEAD")]);
        let out = Command::new("find").arg(w).args(["-exec", "touch", "-h", "-t", "202001010000", "{}", "+"]).output().unwrap();
        assert!(out.status.success());
    }
    /// The Claude desktop app's records: an open session, last active at `ms`, leases `w`.
    fn lease(&mut self, w: &Path, ms: Option<u64>) {
        let d = self.base.join("claude");
        let s = d.join("claude-code-sessions/a/b");
        fs::create_dir_all(&s).unwrap();
        let reg = serde_json::json!({"schemaVersion": 2, "worktrees": {"x": {"path": w, "leasedBy": "local_1"}}});
        fs::write(d.join("git-worktrees.json"), reg.to_string()).unwrap();
        let mut v = serde_json::json!({"title": "quiet one", "isArchived": false});
        if let Some(ms) = ms {
            v["lastActivityAt"] = ms.into();
        }
        fs::write(s.join("local_1.json"), v.to_string()).unwrap();
        self.cfg.claude_desktop_dir = Some(d);
    }
    fn remove(&self, id: &str) -> sparekit_core::ItemResult {
        remove(&self.cfg, &[id.to_string()], false, "test").unwrap().results.remove(0)
    }
}

const WB: &str = "worktree-build";

#[test]
fn build_folders_of_a_dirty_worktree_held_by_a_quiet_session_go_and_come_back() {
    let mut fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "idle");
    fx.lease(&w, Some(1_577_836_800_000));
    let s = fx.scan();
    let wt = s.worktrees.iter().find(|x| x.dir() == w).unwrap();
    assert!(!wt.removable, "the worktree itself stays");
    let (a, b) = (w.join("node_modules"), w.join("app/node_modules"));
    let (ia, ib) = (fx.item(&s, WB, &a), fx.item(&s, WB, &b));
    assert!(ia.removable && ib.removable, "{:?} {:?}", ia.holdings, ib.holdings);
    assert_eq!(ia.name, "idle/node_modules");
    let facts: Vec<&str> = ia.facts.iter().map(|f| f.code.as_str()).collect();
    assert!(facts.contains(&"wt_changes_stay") && facts.contains(&"wt_session_stays"), "{facts:?}");

    // Counted once: as the build folders, not again in the worktree.
    let items: u64 = s.items.iter().filter(|i| i.kind != WB).filter_map(|i| i.size_bytes).sum();
    let all = s.totals.removable_bytes + s.totals.blocked_bytes;
    assert_eq!(all, items + wt.size_bytes.unwrap());

    // Both go in one request: taking the first isn't work on the worktree.
    let rep = remove(&fx.cfg, &[ia.id.clone(), ib.id.clone()], false, "test").unwrap();
    for x in &rep.results {
        assert_eq!(x.outcome, "removed", "{:?}", x.reason);
    }
    assert!(!a.exists() && !b.exists());
    assert_eq!(fs::read_to_string(w.join("draft.txt")).unwrap(), "unsaved\n");
    assert!(w.join("README").is_file());

    let back = sparekit_core::restore(&fx.cfg, &[ia.id.clone(), ib.id.clone()], "test").unwrap();
    assert!(back.iter().all(|x| x.outcome == "restored"));
    assert!(a.join("pkg/index.js").is_file() && b.join("pkg/index.js").is_file());
}

#[test]
fn a_session_active_lately_or_at_an_unknown_time_keeps_the_build_folders() {
    let mut fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "busy");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    fx.lease(&w, Some((now - 6 * 86_400) * 1000));
    let s = fx.scan();
    let it = fx.item(&s, WB, &w.join("node_modules"));
    assert_eq!(codes(it), ["wt_session_recent"]);
    assert_eq!(fx.remove(&it.id).outcome, "refused");
    fx.lease(&w, None);
    assert_eq!(codes(fx.item(&fx.scan(), WB, &w.join("node_modules"))), ["wt_activity_unknown"]);
}

#[test]
fn any_recent_work_in_the_worktree_keeps_its_build_folders() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "wip");
    let nm = w.join("node_modules");
    let check = |what: &str| {
        let s = fx.scan();
        assert_eq!(codes(fx.item(&s, WB, &nm)), ["wt_recent"], "{what}");
        fx.age_worktree(&r, &w);
        assert!(fx.item(&fx.scan(), WB, &nm).removable, "{what}: old again");
    };
    // Written in place, so no folder's date changes.
    fs::write(w.join("README"), "edited\n").unwrap();
    check("an edited file");
    fs::write(w.join("draft.txt"), "more\n").unwrap();
    check("an untracked file");
    fs::write(nm.join("pkg/added.js"), "x").unwrap();
    check("a build");
    // A lower --recent-days doesn't lower this limit.
    let mut low = fx.cfg.clone();
    low.recent_days = 1;
    fs::write(w.join("README"), "again\n").unwrap();
    let three = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
    fs::File::open(w.join("README")).unwrap().set_modified(three).unwrap();
    let s = scan(&low, std::slice::from_ref(&fx.root)).unwrap();
    assert_eq!(codes(fx.item(&s, WB, &nm)), ["wt_recent"]);
}

#[test]
fn a_rewritten_index_is_not_work_when_the_session_is_known_to_be_quiet() {
    let mut fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "polled");
    let g = r.join(".git/worktrees/polled");
    let nm = w.join("node_modules");
    let touch = || assert!(Command::new("touch").arg(g.join("index")).arg(g.join("logs/HEAD")).status().unwrap().success());

    touch();
    assert_eq!(codes(fx.item(&fx.scan(), WB, &nm)), ["wt_recent"], "no record: the index counts");
    fx.lease(&w, Some(1_577_836_800_000));
    assert!(fx.item(&fx.scan(), WB, &nm).removable);
    // A commit is work, whatever the file dates say.
    git(&w, &["commit", "-q", "--allow-empty", "-m", "work"]);
    age(&[g.join("index"), g.join("HEAD"), g.join("logs/HEAD"), w.clone()]);
    assert_eq!(codes(fx.item(&fx.scan(), WB, &nm)), ["wt_recent"]);
}

#[test]
fn work_after_the_scan_keeps_the_build_folder() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "woken");
    let s = fx.scan();
    let it = fx.item(&s, WB, &w.join("node_modules"));
    assert!(it.removable, "{:?}", it.holdings);
    fs::write(w.join("draft.txt"), "more\n").unwrap();
    assert_eq!(fx.remove(&it.id).outcome, "refused");
    assert!(w.join("node_modules/pkg/index.js").is_file());
}

#[test]
fn a_process_in_the_worktree_or_with_a_file_open_in_it_keeps_the_build_folders() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "used");
    let nm = w.join("node_modules");
    let mut inside = Command::new("sleep").arg("60").current_dir(&w).spawn().unwrap();
    let a = fx.scan();
    inside.kill().unwrap();
    inside.wait().unwrap();
    let file = fs::File::open(nm.join("pkg/index.js")).unwrap();
    let mut open = Command::new("sleep").arg("60").current_dir("/").stdin(file).spawn().unwrap();
    let b = fx.scan();
    open.kill().unwrap();
    open.wait().unwrap();
    assert_eq!(codes(fx.item(&a, WB, &nm)), ["wt_in_use"]);
    assert_eq!(codes(fx.item(&b, WB, &nm)), ["wt_in_use"]);
}

#[test]
fn locked_tracked_unignored_or_holding_a_repo_keeps_the_build_folder() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "odd");
    let nm = w.join("node_modules");
    git(&r, &["worktree", "lock", w.to_str().unwrap()]);
    assert_eq!(codes(fx.item(&fx.scan(), WB, &nm)), ["wt_locked"]);
    git(&r, &["worktree", "unlock", w.to_str().unwrap()]);

    fs::create_dir_all(w.join("dist")).unwrap();
    fs::write(w.join("dist/release.zip"), "mine").unwrap();
    fs::create_dir_all(nm.join("pkg/a/b/c")).unwrap();
    git(&nm.join("pkg/a/b/c"), &["init", "-q"]);
    git(&w, &["add", "-f", "app/node_modules/pkg/index.js"]);
    // A link with a build folder's name is not a build folder.
    std::os::unix::fs::symlink(&fx.base, w.join("target")).unwrap();
    fx.age_worktree(&r, &w);
    let s = fx.scan();
    assert_eq!(codes(fx.item(&s, WB, &nm)), ["nested_repo"]);
    assert_eq!(codes(fx.item(&s, WB, &w.join("dist"))), ["not_ignored"]);
    assert!(codes(fx.item(&s, WB, &w.join("app/node_modules"))).contains(&"tracked_files"));
    assert!(!s.items.iter().any(|i| i.path.as_deref() == Some(&w.join("target"))));
}

#[test]
fn a_worktree_that_can_go_whole_does_not_list_its_build_folders() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "done");
    fs::remove_file(w.join("draft.txt")).unwrap();
    fx.age_worktree(&r, &w);
    let s = fx.scan();
    assert!(s.worktrees[0].removable, "{:?}", s.worktrees[0].holdings);
    assert!(!s.items.iter().any(|i| i.kind == WB));
}

#[test]
fn a_clean_downloaded_package_copy_does_not_keep_the_build_folder_but_work_in_it_does() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "swift");
    let nm = w.join("node_modules");
    let up = fx.base.join("upstream");
    fs::create_dir_all(&up).unwrap();
    git(&up, &["init", "-q", "-b", "main"]);
    fs::write(up.join("a"), "a\n").unwrap();
    git(&up, &["add", "."]);
    git(&up, &["commit", "-qm", "a"]);
    let clone = |to: &Path| {
        let _ = fs::remove_dir_all(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        git(&fx.base, &["clone", "-q", up.to_str().unwrap(), to.to_str().unwrap()]);
    };
    let look = || {
        fx.age_worktree(&r, &w);
        let s = fx.scan();
        let it = fx.item(&s, WB, &nm).clone();
        (it.removable, codes(&it).join(","), it.facts.iter().any(|f| f.code == "package_copies"))
    };
    let kept = (false, "nested_repo".to_string(), false);
    let co = nm.join("x/checkouts/pkg");

    clone(&co);
    assert_eq!(look(), (true, String::new(), true));

    fs::write(co.join("new.txt"), "mine").unwrap();
    assert_eq!(look(), kept, "an untracked file");

    clone(&co);
    fs::write(co.join("a"), "mine\n").unwrap();
    assert_eq!(look(), kept, "an edit");
    git(&co, &["stash", "-q"]);
    assert_eq!(look(), kept, "a stash");

    clone(&co);
    git(&co, &["commit", "-q", "--allow-empty", "-m", "mine"]);
    assert_eq!(look(), kept, "a commit");
    git(&co, &["reset", "-q", "--hard", "origin/main"]);
    assert_eq!(look(), kept, "a commit only the reflog has");

    clone(&co);
    git(&co, &["remote", "remove", "origin"]);
    assert_eq!(look(), kept, "no remote");

    clone(&co);
    clone(&nm.join("pkg/other"));
    assert_eq!(look(), kept, "a clone somewhere else, beside a clean copy");
}

#[test]
fn a_worktree_build_folder_with_a_finished_package_is_kept() {
    let fx = fx();
    let r = fx.repo("proj");
    let w = fx.worktree(&r, "ship");
    fs::write(w.join("app/node_modules/pkg/x.dmg"), "theirs").unwrap();
    fs::create_dir_all(w.join("build/out")).unwrap();
    fs::write(w.join(".gitignore"), "node_modules/\nbuild/\n").unwrap();
    fs::write(w.join("build/out/app-release.aab"), "signed").unwrap();
    fx.age_worktree(&r, &w);
    let s = fx.scan();
    assert_eq!(codes(fx.item(&s, WB, &w.join("build"))), ["release_files"]);
    assert!(fx.item(&s, WB, &w.join("app/node_modules")).removable, "a downloaded package isn't yours");
}

/// A policy approved beforehand removes, without asking, only what the scan offers of its
/// kinds, under its folders and old enough, until its cap; and every removal names it.
#[test]
fn a_policy_removes_only_what_a_person_would_be_offered_and_says_so() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let fx = fx();
    let (a, b) = (fx.repo("a"), fx.repo("b"));
    fx.age_repo(&a);
    fx.age_repo(&b);
    let fresh = fx.repo("fresh");
    let me = fs::metadata(&fx.base).unwrap().uid();
    let policy = |cap_gb: &str, kinds: &str| {
        let p = fx.base.join("state/policy.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let until = sparekit_core::util::iso(sparekit_core::util::now_secs() + 30 * 86_400);
        fs::write(&p, format!(
            r#"{{"v":1,"kinds":[{kinds}],"roots":["{}"],"older_than_days":14,"max_per_run_gb":{cap_gb},"until":"{}"}}"#,
            fx.root.display(), &until[..10])).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        p
    };
    // Not its kinds: nothing goes.
    let p = policy("5", r#""cache""#);
    let run = sparekit_core::policy::run(&fx.cfg, &p, me, false).unwrap();
    assert!(run.removed.is_empty(), "{:?}", run.removed);
    // A dry run says what would go, and removes nothing.
    let p = policy("5", r#""build-dir""#);
    let dry = sparekit_core::policy::run(&fx.cfg, &p, me, true).unwrap();
    assert_eq!(dry.removed.len(), 2, "{:?}", dry);
    assert!(a.join("node_modules").exists() && b.join("node_modules").exists());
    // A cap smaller than one folder leaves everything, and says so.
    let p = policy("0.000001", r#""build-dir""#);
    let capped = sparekit_core::policy::run(&fx.cfg, &p, me, false).unwrap();
    assert!(capped.removed.is_empty() && capped.over_cap.len() == 2, "{capped:?}");
    // The real run: the old repos' build folders go, the fresh one's stays.
    let p = policy("5", r#""build-dir""#);
    let run = sparekit_core::policy::run(&fx.cfg, &p, me, false).unwrap();
    assert_eq!(run.removed.len(), 2, "{run:?}");
    assert!(!a.join("node_modules").exists() && !b.join("node_modules").exists());
    assert!(fresh.join("node_modules").exists(), "too new for the policy, and for a person");
    let log = fs::read_to_string(fx.base.join("state/log.jsonl")).unwrap();
    assert_eq!(log.matches(&format!("\"via\":\"policy:{}\"", run.policy.hash)).count(), 4, "a line before and after each");
    // A file owned by the user shows no one's approval outside tests.
    assert!(sparekit_core::policy::run(&fx.cfg, &p, 0, true).unwrap_err().contains("owned by root"));
}

/// A part of the scan the user's settings leave out is left out of a policy run too.
#[test]
fn a_policy_scans_only_what_skip_allows() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut fx = fx();
    let a = fx.repo("a");
    fx.age_repo(&a);
    let me = fs::metadata(&fx.base).unwrap().uid();
    let p = fx.base.join("state/policy.json");
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let until = sparekit_core::util::iso(sparekit_core::util::now_secs() + 30 * 86_400);
    fs::write(&p, format!(
        r#"{{"v":1,"kinds":["build-dir"],"roots":["{}"],"older_than_days":14,"max_per_run_gb":5,"until":"{}"}}"#,
        fx.root.display(), &until[..10])).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
    fx.cfg.caches = false;
    let run = sparekit_core::policy::run(&fx.cfg, &p, me, true).unwrap();
    assert!(run.removed.is_empty(), "{:?}", run.removed);
    fx.cfg.caches = true;
    assert_eq!(sparekit_core::policy::run(&fx.cfg, &p, me, true).unwrap().removed.len(), 1);
}

/// A kind the user turned off is never acted on by a policy that names it.
#[test]
fn a_policy_never_acts_on_a_kind_that_is_off() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut fx = fx();
    let a = fx.repo("a");
    fx.age_repo(&a);
    let me = fs::metadata(&fx.base).unwrap().uid();
    let p = fx.base.join("state/policy.json");
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let until = sparekit_core::util::iso(sparekit_core::util::now_secs() + 30 * 86_400);
    fs::write(&p, format!(
        r#"{{"v":1,"kinds":["build-dir"],"roots":["{}"],"older_than_days":14,"max_per_run_gb":5,"until":"{}"}}"#,
        fx.root.display(), &until[..10])).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
    fx.cfg.skip_kinds = vec!["build-dir".into()];
    let run = sparekit_core::policy::run(&fx.cfg, &p, me, false).unwrap();
    assert!(run.removed.is_empty() && run.refused.is_empty(), "{run:?}");
    assert!(a.join("node_modules").exists());
    fx.cfg.skip_kinds.clear();
    assert_eq!(sparekit_core::policy::run(&fx.cfg, &p, me, true).unwrap().removed.len(), 1);
}

/// A machine with no trash: what is removed waits in sparekit's own folder, comes back
/// from there, and is deleted only after the days it is held for.
#[test]
fn with_no_trash_a_build_folder_is_held_then_deleted() {
    let mut fx = fx();
    fx.cfg.trash_dir = None;
    let r = fx.repo("old");
    fx.age_repo(&r);
    let nm = r.join("node_modules");
    let s = fx.scan();
    assert_eq!(codes(fx.item(&s, "build-dir", &nm)), ["no_trash"], "neither a trash nor a holding folder: it stays");

    let held = fx.base.join("state/held");
    fx.cfg.own_trash_dir = Some(held.clone());
    fx.cfg.hold_days = 3;
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &nm).clone();
    assert!(it.removable, "{:?}", it.holdings);
    let note = it.facts.iter().find(|f| f.code == "held_note").expect("the item says it is held, not trashed");
    assert_eq!(note.args["days"], "3");
    assert!(!held.exists(), "a scan makes nothing");

    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    let slots = || -> Vec<std::path::PathBuf> { fs::read_dir(&held).unwrap().flatten().map(|e| e.path()).collect() };
    assert_eq!(slots().len(), 1);
    let slot = slots().remove(0);
    assert!(slot.join("node_modules/pkg/index.js").is_file() && !nm.exists());
    {
        use std::os::unix::fs::PermissionsExt;
        for d in [&held, &slot] {
            assert_eq!(fs::metadata(d).unwrap().permissions().mode() & 0o777, 0o700, "{}", d.display());
        }
    }

    // It comes back, and the folder it waited in goes at the next removal.
    sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test").unwrap();
    assert!(nm.join("pkg/index.js").is_file());
    assert!(sparekit_core::own_trash::expire(&fx.cfg).is_empty());
    assert!(slots().is_empty(), "an emptied folder is cleared away");

    // Removed again, and old enough: only a folder that carries a removal's name, and a
    // time that has passed, is deleted. A link, a stranger's folder and a time ahead stay.
    fx.age_repo(&r);
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &nm).clone();
    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(sparekit_core::own_trash::expire(&fx.cfg).is_empty(), "held for less than its days");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let old = held.join(format!("{}-7", now - 3 * 86_400 - 5));
    fs::rename(slots().remove(0), &old).unwrap();
    let precious = fx.base.join("precious");
    fs::create_dir_all(precious.join("work")).unwrap();
    fs::write(precious.join("work/thesis.txt"), "x").unwrap();
    std::os::unix::fs::symlink(&precious, held.join(format!("{}-8", now - 9 * 86_400))).unwrap();
    fs::create_dir_all(held.join("mine/keep")).unwrap();
    fs::create_dir_all(held.join(format!("{}-9/keep", now + 9 * 86_400))).unwrap();
    fs::create_dir_all(held.join(format!("{}-10/keep", now - 2 * 86_400))).unwrap();

    assert_eq!(sparekit_core::own_trash::expire(&fx.cfg), vec![old.clone()]);
    assert!(!old.exists());
    assert!(precious.join("work/thesis.txt").is_file(), "a link in the holding folder is never followed");
    assert_eq!(slots().len(), 4, "{:?}", slots());
    let log = fs::read_to_string(fx.cfg.state_dir.join("log.jsonl")).unwrap();
    assert!(log.lines().last().unwrap().contains("held-deleted"), "the deletion is written down");
    // What was deleted is said to be gone, and the log still reads.
    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test");
    assert!(!nm.exists() && !matches!(&back, Ok(b) if b.iter().any(|x| x.outcome == "restored")), "nothing comes back");
    assert!(sparekit_core::proof::history(&fx.cfg).is_ok());
}

/// A system that removes build folders only: one of a repo goes and comes back; a tool's
/// old version is shown with the reason, and stays.
#[test]
fn where_only_build_folders_are_removed_other_kinds_stay() {
    let mut fx = fx();
    fx.cfg.only_kinds = vec!["build-dir".into()];
    let r = fx.repo("old");
    fx.age_repo(&r);
    let nm = r.join("node_modules");
    let s = fx.scan();
    let it = fx.item(&s, "build-dir", &nm).clone();
    assert!(it.removable, "{:?}", it.holdings);
    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test").unwrap();
    assert!(nm.join("pkg/index.js").is_file());

    for i in s.items.iter().filter(|i| i.kind != "build-dir" && i.method.as_str() != "none") {
        assert!(!i.removable && codes(i).contains(&"not_here"), "{} {}: {:?}", i.kind, i.name, i.holdings);
    }
}
