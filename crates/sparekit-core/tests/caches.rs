//! Build output and caches. Every test builds its own repos, a fake Xcode folder, a fake
//! Trash and fake package caches in a temp dir. Nothing real is touched.

use sparekit_core::{remove, scan, Config, Item, ScanReport};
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
        age(&[r.join(".git/index"), r.join(".git/HEAD"), r.join(".git/logs/HEAD"), r.join("node_modules")]);
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, std::slice::from_ref(&self.root)).expect("scan")
    }
    fn item<'a>(&self, r: &'a ScanReport, kind: &str, path: &Path) -> &'a Item {
        r.items
            .iter()
            .find(|i| i.kind == kind && i.path.as_deref() == Some(path))
            .unwrap_or_else(|| panic!("no {kind} at {}: {:#?}", path.display(), r.items))
    }
}

fn codes(i: &Item) -> Vec<&str> {
    i.blockers.iter().map(|f| f.code.as_str()).collect()
}

#[test]
fn build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back() {
    let fx = fx();
    let r = fx.repo("old");
    fx.age_repo(&r);
    let s = fx.scan();
    let nm = r.join("node_modules");
    let it = fx.item(&s, "build-dir", &nm);
    assert!(it.removable, "{:?}", it.blockers);
    assert_eq!(it.name, "old/node_modules");
    assert_eq!(it.comes_back.code, "cb_build");
    assert!(it.comes_back.args["how"].contains("npm"));

    let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!nm.exists());
    assert!(fx.base.join("trash/node_modules/pkg/index.js").is_file());
    assert!(r.join("README").is_file(), "only the build folder goes");

    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&it.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(nm.join("pkg/index.js").is_file());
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
    assert_eq!(s.scope.devices.caches.repos_recent, 1);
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

#[test]
fn small_build_folders_are_not_listed() {
    let mut fx = fx();
    fx.cfg.min_build_bytes = 10 * 1024 * 1024;
    let r = fx.repo("tiny");
    fx.age_repo(&r);
    let s = fx.scan();
    assert!(!s.items.iter().any(|i| i.kind == "build-dir"));
    assert_eq!(s.scope.devices.caches.repos_checked, 1);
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
    assert!(o.removable, "{:?}", o.blockers);
    assert!(o.facts.iter().any(|x| x.code == "derived_orphan"), "{:?}", o.facts);
    let rep = remove(&fx.cfg, std::slice::from_ref(&o.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!old.exists() && fresh.exists());
}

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
