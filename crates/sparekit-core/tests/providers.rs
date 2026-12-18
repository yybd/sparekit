//! Every provider on one made-up machine. Each provider has its own tests for its rules;
//! this runs them all together through the scan, the way they run for a user, and checks
//! what every resource must carry whoever found it. A provider added without something here
//! to find is a test to add. Everything is in a temp dir; nothing real is touched.

use sparekit_core::{scan, Config, Resource};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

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

fn put(base: &Path, rel: &str, bytes: usize) {
    let p = base.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![7u8; bytes]).unwrap();
}

/// A little of everything a developer's Mac has: a repo with a worktree and its build output,
/// a package cache, Xcode's build data, a model, an agent's scratch folder, an emulator and a
/// virtual machine's disk.
fn machine(base: &Path) -> Config {
    let repo = base.join("root/app");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join(".gitignore"), "node_modules/\n").unwrap();
    fs::write(repo.join("README"), "hi\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "init"]);
    let wt = repo.join(".claude/worktrees/feat");
    git(&repo, &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()]);
    put(&wt, "node_modules/pkg/index.js", 64 * 1024);
    // Work of its own, so the worktree stays and its build output is judged apart.
    put(&wt, "notes.txt", 10);
    put(&repo, "node_modules/pkg/index.js", 64 * 1024);

    put(base, "caches/npm/blob", 8192);
    put(base, "xcode/DerivedData/App-abc/Build/x.o", 8192);
    put(base, "models/whisper/large.pt", 32 * 1024);
    put(base, "tmp/s/100000000001/scratchpad/old.txt", 100);
    let avd = base.join("avd/Pixel.avd");
    fs::create_dir_all(&avd).unwrap();
    fs::write(avd.join("config.ini"), "AvdId=Pixel\navd.ini.displayname=Pixel\nimage.sysdir.1=system-images/android-34/google_apis/arm64-v8a/\n").unwrap();
    put(&avd, "userdata-qemu.img", 32 * 1024);
    put(base, "colima/_lima/_disks/default/datadisk", 32 * 1024);
    fs::create_dir_all(base.join("trash")).unwrap();
    // Old, so the rules about recent use have their say.
    let ok = Command::new("find").arg(base).args(["-exec", "touch", "-h", "-t", "202001010000", "{}", "+"]).status().unwrap();
    assert!(ok.success());

    let mut cfg = Config::isolated(base.join("state"));
    cfg.caches = true;
    cfg.ai = true;
    cfg.devices = true;
    cfg.processes = true;
    cfg.recent_days = 7;
    cfg.tool_days = 7;
    cfg.device_days = 7;
    cfg.min_build_bytes = 1;
    cfg.trash_dir = Some(base.join("trash"));
    cfg.xcode_dir = Some(base.join("xcode"));
    cfg.cache_dirs = vec![("npm".into(), base.join("caches/npm"), "npm cache clean --force".into())];
    cfg.model_dirs = vec![("Whisper".into(), base.join("models/whisper"))];
    cfg.agent_temp_dirs = vec![("Claude Code".into(), base.join("tmp"))];
    cfg.avd_home = Some(base.join("avd"));
    cfg.vm_dirs = vec![("colima".into(), base.join("colima/_lima/_disks"))];
    cfg
}

#[test]
fn every_provider_runs_on_one_machine_and_every_resource_carries_its_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let cfg = machine(&base);
    let r = scan(&cfg, &[base.join("root")]).expect("scan");

    let every: Vec<&Resource> = r.worktrees.iter().chain(&r.items).chain(&r.processes).chain(&r.sessions).collect();
    let kinds: BTreeSet<&str> = every.iter().map(|i| i.kind.as_str()).collect();
    // One of each provider's, at least.
    for k in ["worktree", "worktree-build", "build-dir", "cache", "xcode-derived", "ai-model", "agent-temp", "android-avd", "vm"] {
        assert!(kinds.contains(k), "nothing of kind {k}: found {kinds:?}");
    }
    let mut ids = BTreeSet::new();
    for i in &every {
        let who = format!("{} {}", i.kind, i.name);
        assert!(ids.insert(i.id.clone()), "{who}: its id is another's too");
        assert!(!i.key.is_empty(), "{who}: no key");
        // What can be removed or stopped is checked to be the same thing right before.
        assert!(i.method == "none" || !i.fingerprint.is_empty(), "{who}: no fingerprint to recheck");
        // What was asked about it, and the verdict that follows from the answers.
        assert!(!i.evidence.is_empty(), "{who}: no evidence");
        assert!(!i.outcome.is_empty(), "{who}: no verdict");
        assert!(!i.removable || i.blockers.is_empty(), "{who}: removable with {:?}", i.blockers);
        assert!(!i.removable || i.method != "none", "{who}: removable with no way to remove it");
        for f in i.facts.iter().chain(&i.blockers) {
            assert_ne!(sparekit_core::fact_en(f), f.code, "{who}: {} isn't said in words", f.code);
        }
        // Inside the folders the scan was given, or in the places the settings name.
        if let Some(p) = &i.path {
            assert!(p.starts_with(&base), "{who}: {} is outside the made-up machine", p.display());
        }
    }
    // Every source a provider looked at is said.
    assert!(r.scope.sources.iter().all(|s| !s.by.is_empty() && !s.code.is_empty()), "{:?}", r.scope.sources);
}
