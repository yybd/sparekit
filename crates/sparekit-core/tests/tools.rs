//! AI models, agents' data, old tool versions and Xcode archives. Everything is built in
//! a temp dir, with a fake Trash and a fake rustup. Nothing real is touched.

use sparekit_core::{remove, restore, scan, Config, Item, ScanReport};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    cfg: Config,
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for d in ["root", "trash"] {
        fs::create_dir_all(base.join(d)).unwrap();
    }
    let mut cfg = Config::isolated(base.join("state"));
    cfg.trash_dir = Some(base.join("trash"));
    cfg.min_build_bytes = 1;
    cfg.recent_days = 7;
    cfg.tool_days = 7;
    Fx { _tmp: tmp, base, cfg }
}

impl Fx {
    fn put(&self, p: &str, text: &str) -> PathBuf {
        let f = self.base.join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, text).unwrap();
        f
    }
    fn repo(&self, name: &str, file: &str, text: &str) {
        self.put(&format!("root/{name}/{file}"), text);
        let r = self.base.join("root").join(name);
        assert!(Command::new("git").arg("-C").arg(r).args(["init", "-q"]).status().unwrap().success());
    }
    /// Everything built so far was last used in 2020.
    fn age(&self) {
        for d in fs::read_dir(&self.base).unwrap().flatten().filter(|d| d.file_name() != "root") {
            let ok = Command::new("find")
                .arg(d.path())
                .args(["-exec", "touch", "-h", "-t", "202001010000", "{}", "+"])
                .status()
                .unwrap();
            assert!(ok.success());
        }
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, &[self.base.join("root")]).unwrap()
    }
}

fn get<'a>(r: &'a ScanReport, name: &str) -> &'a Item {
    r.items.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no {name}: {:#?}", r.items))
}
fn codes(i: &Item) -> Vec<&str> {
    i.blockers.iter().map(|f| f.code.as_str()).collect()
}

fn hub(fx: &mut Fx) -> PathBuf {
    let hub = fx.base.join("hub");
    fx.put("hub/blobs/.huggingface-shared-blobs", "1");
    fx.put("hub/blobs/aa/only", &"x".repeat(50_000));
    fx.put("hub/blobs/aa/only.refs", "r");
    fx.put("hub/blobs/bb/both", &"y".repeat(50_000));
    for (m, blobs) in [("models--org--one", vec!["aa/only", "bb/both"]), ("models--org--two", vec!["bb/both"])] {
        fx.put(&format!("hub/{m}/blobs/small"), "config");
        for b in blobs {
            symlink(format!("../../blobs/{b}"), hub.join(m).join("blobs").join(b.replace('/', "-"))).unwrap();
        }
    }
    fx.cfg.ai = true;
    fx.cfg.model_dirs = vec![("Hugging Face".into(), hub.clone())];
    hub
}

#[test]
fn a_model_goes_with_its_own_files_and_leaves_the_shared_ones() {
    let mut fx = fx();
    let hub = hub(&mut fx);
    fx.age();
    let s = fx.scan();
    let one = get(&s, "org/one");
    assert!(one.removable, "{:?}", one.blockers);
    assert!(one.size_bytes.unwrap() >= 50_000);
    assert!(one.size_bytes.unwrap() < 100_000, "the shared file isn't freed, so it isn't counted");
    assert!(one.facts.iter().any(|f| f.code == "model_shared"));

    let rep = remove(&fx.cfg, std::slice::from_ref(&one.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!hub.join("models--org--one").exists());
    assert!(!hub.join("blobs/aa/only").exists());
    assert!(hub.join("blobs/bb/both").exists());
    assert!(hub.join("models--org--two").exists());

    let back = restore(&fx.cfg, std::slice::from_ref(&one.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(fs::metadata(hub.join("models--org--one/blobs/aa-only")).is_ok());
}

#[test]
fn an_unknown_hugging_face_layout_is_kept() {
    let mut fx = fx();
    let hub = hub(&mut fx);
    fs::write(hub.join("blobs/.huggingface-shared-blobs"), "2").unwrap();
    fx.age();
    assert_eq!(codes(get(&fx.scan(), "org/one")), ["hf_layout"]);
}

#[test]
fn a_recent_or_open_model_is_kept_and_agent_data_is_only_shown() {
    let mut fx = fx();
    let old = fx.put("whisper/old.pt", "weights");
    fx.put("lms/org/model/m.gguf", "weights");
    fx.put("claude/projects/a/chat.jsonl", "{}");
    fx.age();
    fx.put("whisper/new.pt", "weights");
    fx.cfg.ai = true;
    fx.cfg.model_dirs =
        vec![("Whisper".into(), fx.base.join("whisper")), ("LM Studio".into(), fx.base.join("lms"))];
    fx.cfg.ai_data = vec![("Claude Code".into(), fx.base.join("claude/projects"), "chats".into())];
    let s = fx.scan();
    assert!(get(&s, "Whisper old").removable);
    // Nothing tells a downloaded one from one the user made.
    assert_eq!((codes(get(&s, "org/model")), get(&s, "org/model").outcome.as_str()), (vec!["model_imported"], "review"));
    assert_eq!(codes(get(&s, "Whisper new")), ["model_recent"]);
    let chats = get(&s, "Claude Code");
    assert_eq!(codes(chats), ["ai_report_only"]);
    let rep = remove(&fx.cfg, std::slice::from_ref(&chats.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");

    fx.cfg.check_processes = true;
    let held = fs::File::open(&old).unwrap();
    let mut child = Command::new("sleep").arg("60").current_dir("/").stdin(held).spawn().unwrap();
    let s = fx.scan();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(codes(get(&s, "Whisper old")).contains(&"model_open"), "{:?}", get(&s, "Whisper old").blockers);
}

#[test]
fn an_ndk_goes_only_when_no_project_may_need_it() {
    let mut fx = fx();
    for v in ["26.1.10909125", "27.0.12077973", "28.2.13676358"] {
        fx.put(&format!("sdk/ndk/{v}/source.properties"), v);
    }
    fx.age();
    fx.cfg.caches = true;
    fx.cfg.android_sdk = Some(fx.base.join("sdk"));
    fx.repo("app", "android/build.gradle", "ndkVersion = \"27.0.12077973\"");
    let s = fx.scan();
    assert!(get(&s, "Android NDK 26.1.10909125").removable);
    assert_eq!(codes(get(&s, "Android NDK 27.0.12077973")), ["version_used"]);
    assert_eq!(codes(get(&s, "Android NDK 28.2.13676358")), ["version_newest"]);

    // A project that starts to need it after the scan is noticed at removal.
    let id = get(&s, "Android NDK 26.1.10909125").id.clone();
    fx.repo("other", "app/build.gradle.kts", "ndkVersion = flutter.ndkVersion");
    let rep = remove(&fx.cfg, &[id], false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_ref().unwrap().contains("other"), "{:?}", rep.results[0].reason);
}

#[test]
fn a_browser_no_playwright_install_asks_for_goes() {
    let mut fx = fx();
    let pkg = fx.base.join("pkg");
    fx.put("pkg/browsers.json", r#"{"browsers":[{"name":"chromium","revision":"200"}]}"#);
    fx.put("pw/chromium-200/x", "b");
    fx.put("pw/chromium-100/x", "b");
    fx.put("pw/.links/one", pkg.to_str().unwrap());
    fx.age();
    fx.cfg.caches = true;
    fx.cfg.playwright_dir = Some(fx.base.join("pw"));
    let s = fx.scan();
    assert!(get(&s, "chromium 100").removable, "{:?}", get(&s, "chromium 100").blockers);
    assert_eq!(codes(get(&s, "chromium 200")), ["playwright_used"]);
    fs::write(pkg.join("browsers.json"), "not json").unwrap();
    assert_eq!(codes(get(&fx.scan(), "chromium 100")), ["playwright_unclear"]);
}

#[test]
fn rust_toolchains_go_through_rustup() {
    let mut fx = fx();
    for t in ["stable-x", "1.79.0-x", "nightly-x"] {
        fx.put(&format!("rustup/toolchains/{t}/bin/rustc"), "r");
    }
    fx.put("rustup/settings.toml", "default_toolchain = \"stable-x\"\n");
    fx.age();
    let log = fx.base.join("calls");
    let fake = fx.put("bin/rustup", &format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display()));
    fx.cfg.caches = true;
    fx.cfg.rustup_home = Some(fx.base.join("rustup"));
    fx.cfg.rustup = Some(vec!["/bin/sh".into(), fake.to_string_lossy().into_owned()]);
    fx.repo("r", "rust-toolchain.toml", "[toolchain]\nchannel = \"1.79\" # pinned\n");
    let s = fx.scan();
    assert_eq!(codes(get(&s, "Rust stable-x")), ["rust_default"]);
    assert_eq!(codes(get(&s, "Rust 1.79.0-x")), ["version_used"]);
    let id = get(&s, "Rust nightly-x").id.clone();
    assert_eq!(remove(&fx.cfg, &[id], false, "test").unwrap().results[0].outcome, "removed");
    assert_eq!(fs::read_to_string(&log).unwrap().trim(), "toolchain uninstall nightly-x");

    fs::write(fx.base.join("rustup/settings.toml"), "").unwrap();
    assert!(codes(get(&fx.scan(), "Rust nightly-x")).contains(&"rust_no_default"));
}

#[test]
fn archives_are_only_shown() {
    let mut fx = fx();
    let a = fx.base.join("xcode/Archives/2026-01-01/App 1.xcarchive");
    fs::create_dir_all(&a).unwrap();
    fs::write(
        a.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>ApplicationProperties</key><dict>
        <key>ApplicationPath</key><string>Applications/Demo.app</string>
        <key>CFBundleShortVersionString</key><string>1.2</string><key>CFBundleVersion</key><string>34</string>
        </dict></dict></plist>"#,
    )
    .unwrap();
    fx.cfg.caches = true;
    fx.cfg.xcode_dir = Some(fx.base.join("xcode"));
    let s = fx.scan();
    let i = s.items.iter().find(|i| i.kind == "xcode-archive").unwrap();
    if Path::new("/usr/bin/plutil").exists() {
        assert_eq!(i.name, "Demo 1.2 (34)");
    }
    assert!(!i.removable);
    assert_eq!(codes(i), ["archive_report_only"]);
}

#[test]
fn an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old() {
    let mut fx = fx();
    let open = "11111111-2222-3333-4444-555555555555";
    let ended = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    fx.put("tmp/s/100000000001/scratchpad/old.bin", "left behind");
    fx.put(&format!("tmp/-proj/{open}/tasks/out.txt"), "output");
    fx.put(&format!("tmp/-proj/{ended}/tasks/out.txt"), "output");
    fx.put("tmp/s/100000000003/scratchpad/busy.txt", "x");
    fx.put("tmp/other/not-a-session/x", "x");
    // A session that is running: its record names this test's own process.
    fx.put("sessions/1.json", &format!(r#"{{"pid": {}, "cwd": "/", "sessionId": "{open}"}}"#, std::process::id()));
    fx.age();
    fx.put("tmp/s/100000000002/scratchpad/new.bin", "today's");
    fx.cfg.ai = true;
    fx.cfg.check_processes = true;
    fx.cfg.claude_sessions_dir = Some(fx.base.join("sessions"));
    fx.cfg.agent_temp_dirs = vec![("Claude Code".into(), fx.base.join("tmp"))];
    let busy = fx.base.join("tmp/s/100000000003/scratchpad");
    let mut child = Command::new("sleep").arg("30").current_dir(&busy).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let s = fx.scan();
    child.kill().ok();
    child.wait().ok();

    let old = get(&s, "Claude Code scratch folder 100000000001");
    assert!(old.removable, "{:?}", old.blockers);
    assert_eq!(old.method, "trash");
    assert!(old.facts.iter().any(|f| f.code == "temp_no_session"), "it says it can't name the session");
    assert_eq!(codes(get(&s, "Claude Code scratch folder 100000000002")), ["recent"]);
    assert_eq!(codes(get(&s, "Claude Code scratch folder 100000000003")), ["temp_in_use"]);
    assert_eq!(codes(get(&s, "Claude Code scratch folder 11111111-222")), ["temp_session_open"]);
    assert!(get(&s, "Claude Code scratch folder aaaaaaaa-bbb").removable);

    // No process, but the desktop app still lists the session as open; then its file breaks.
    let file = format!("desktop/claude-code-sessions/a/b/local_{ended}.json");
    for (text, code) in [(format!(r#"{{"isArchived": false, "cliSessionId": "{ended}"}}"#), "temp_session_idle"), ("{".into(), "temp_sessions_unknown")] {
        fx.put(&file, &text);
        fx.cfg.claude_desktop_dir = Some(fx.base.join("desktop"));
        assert_eq!(codes(get(&fx.scan(), "Claude Code scratch folder aaaaaaaa-bbb")), [code]);
    }
    fx.put(&file, &format!(r#"{{"isArchived": true, "cliSessionId": "{ended}"}}"#));
    let s = fx.scan();
    let old = get(&s, "Claude Code scratch folder 100000000001");
    assert!(get(&s, "Claude Code scratch folder aaaaaaaa-bbb").removable);
    assert!(!s.items.iter().any(|i| i.name.contains("not-a-sessi")), "only session folders are items");

    // It goes to the Trash and comes back whole.
    let rep = remove(&fx.cfg, std::slice::from_ref(&old.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!fx.base.join("tmp/s/100000000001").exists());
    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&old.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert_eq!(fs::read_to_string(fx.base.join("tmp/s/100000000001/scratchpad/old.bin")).unwrap(), "left behind");
    assert!(back[0].checks.iter().all(|c| c.ok));
}
