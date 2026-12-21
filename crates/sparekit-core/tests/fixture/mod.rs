//! The made-up machine: something of every kind sparekit finds, kept and offered, laid out as
//! a Mac lays it out, as Linux does or as Windows does. Everything is in a temp dir that stands for the home
//! folder. The only processes are the ones it starts, under names in that folder, and it ends
//! them when it is dropped.
//!
//! On Windows the Mac layout isn't built (its simulators are a shell script), programs left
//! behind aren't started (`start` is a shell's), and a program of the machine's own is a
//! copy of one of Windows's, under its name.
//!
//! Tested by: `tests/providers.rs` (`every_kind_has_a_resource_on_the_made_up_machine`,
//! `the_fixture_answers_what_it_answered`, `the_linux_layout_answers_the_same`).

#![allow(dead_code)]

use serde_json::{json, Value};
use sparekit_core::{scan, Config, Resource, ScanReport};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Mac,
    Linux,
    Windows,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Mac => "mac",
            Layout::Linux => "linux",
            Layout::Windows => "windows",
        }
    }
    /// The layouts this system builds: a Mac's simulators are a shell script.
    pub fn here() -> [Layout; 2] {
        if cfg!(windows) { [Layout::Linux, Layout::Windows] } else { [Layout::Mac, Layout::Linux] }
    }
    /// The layout of the system the tests run on.
    pub fn this() -> Layout {
        if cfg!(target_os = "macos") { Layout::Mac } else if cfg!(windows) { Layout::Windows } else { Layout::Linux }
    }
    /// Where each system keeps a thing, under the home folder: the places of `Config::from_env`
    /// for that system. `None`: the system has no such source.
    fn place(self, what: &str) -> Option<&'static str> {
        let mac = self == Layout::Mac;
        if self == Layout::Windows {
            return Some(match what {
                "trash" => "$Recycle.Bin/S-1-5-21-0-0-0-1001",
                "caches" => "AppData/Local",
                "android-sdk" => "AppData/Local/Android/Sdk",
                "claude-app" => "AppData/Roaming/Claude",
                _ => return None,
            });
        }
        Some(match what {
            "trash" => if mac { ".Trash" } else { ".local/share/Trash/files" },
            "caches" => if mac { "Library/Caches" } else { ".cache" },
            "xcode" if mac => "Library/Developer/Xcode",
            "android-sdk" => if mac { "Library/Android/sdk" } else { "Android/Sdk" },
            "ios-backups" if mac => "Library/Application Support/MobileSync/Backup",
            "claude-app" => if mac { "Library/Application Support/Claude" } else { ".config/Claude" },
            "simctl" if mac => "sim",
            _ => return None,
        })
    }
}

/// The session's identity in its records.
pub const SID: &str = "0a0a0a0a-1111-4222-8333-444455556666";

pub struct Machine {
    _tmp: tempfile::TempDir,
    /// The home folder.
    pub home: PathBuf,
    pub cfg: Config,
    pub layout: Layout,
    /// Processes it started, each with the parts of its command line that name this home.
    pids: Vec<i32>,
    /// On Windows, the processes it started, held so their numbers aren't another's.
    #[cfg(windows)]
    children: Vec<std::process::Child>,
}

impl Drop for Machine {
    #[cfg(windows)]
    fn drop(&mut self) {
        for c in &mut self.children {
            if c.try_wait().ok().flatten().is_none() {
                // With what it started.
                Command::new("taskkill").args(["/PID", &c.id().to_string(), "/T", "/F"]).output().ok();
                let _ = c.kill();
            }
            let _ = c.wait();
        }
    }
    #[cfg(unix)]
    fn drop(&mut self) {
        for &pid in &self.pids {
            if self.runs(pid) {
                // Its own children first: the shells here start a `sleep` each.
                let quiet = || std::process::Stdio::null();
                Command::new("pkill").args(["-P", &pid.to_string()]).stderr(quiet()).status().ok();
                Command::new("kill").arg(pid.to_string()).stderr(quiet()).status().ok();
            }
        }
    }
}

pub fn git(dir: &Path, args: &[&str]) {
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
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64
}

fn iso_now() -> String {
    sparekit_core::util::iso(sparekit_core::util::now_secs())
}

/// When `p` and everything in it were last used: `stamp` is `touch -t`'s, or None for now.
/// Links are dated themselves, not what they lead to.
#[cfg(unix)]
pub fn date(p: &Path, stamp: Option<&str>) {
    let mut c = Command::new("find");
    c.arg(p).args(["-exec", "touch", "-h"]);
    if let Some(s) = stamp {
        c.args(["-t", s]);
    }
    assert!(c.args(["{}", "+"]).status().unwrap().success());
}

#[cfg(windows)]
pub fn date(p: &Path, stamp: Option<&str>) {
    use std::os::windows::fs::OpenOptionsExt;
    // Only the stamps used here: 2020 and 2021, at midnight on the first of January.
    let t = match stamp {
        None => SystemTime::now(),
        Some("202001010000") => SystemTime::UNIX_EPOCH + Duration::from_secs(1_577_836_800),
        Some("202101010000") => SystemTime::UNIX_EPOCH + Duration::from_secs(1_609_459_200),
        Some(s) => panic!("no date for {s}"),
    };
    // FILE_WRITE_ATTRIBUTES; a folder opened as one, a link as itself.
    let f = fs::OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000 | 0x0020_0000).open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    f.set_times(fs::FileTimes::new().set_accessed(t).set_modified(t)).unwrap();
    drop(f);
    let m = fs::symlink_metadata(p).unwrap();
    if m.is_dir() && !m.file_type().is_symlink() {
        for e in fs::read_dir(p).unwrap() {
            date(&e.unwrap().path(), stamp);
        }
    }
}

/// A name for `waitfor` to wait on, no other's: it refuses one another process waits for,
/// and tests run side by side.
pub fn signal() -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    format!("sparekit{}x{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// A link at `at` to `to`.
fn link(to: &Path, at: &Path) {
    #[cfg(unix)]
    symlink(to, at).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(to, at).unwrap_or_else(|e| panic!("a link needs the right to make one (an administrator, or developer mode): {e}"));
}

impl Machine {
    /// An empty home, laid out as `layout`, with the settings pointed at its places and every
    /// part of the scan turned on.
    pub fn empty(layout: Layout) -> Machine {
        let tmp = tempfile::tempdir().unwrap();
        let home = sparekit_core::util::canon(tmp.path());
        let at = |what: &str| layout.place(what).map(|p| home.join(p));
        for d in ["Developer", "bin"] {
            fs::create_dir_all(home.join(d)).unwrap();
        }
        fs::create_dir_all(at("trash").unwrap()).unwrap();
        let mut cfg = Config::isolated(home.join("state"));
        cfg.caches = true;
        cfg.ai = true;
        cfg.devices = true;
        cfg.processes = true;
        cfg.recent_days = 7;
        cfg.tool_days = 7;
        cfg.device_days = 7;
        cfg.min_build_bytes = 1;
        cfg.trash_dir = at("trash");
        cfg.xcode_dir = at("xcode");
        cfg.android_sdk = at("android-sdk");
        cfg.avd_home = Some(home.join(".android/avd"));
        cfg.vm_dirs = vec![("colima".into(), home.join(".colima/_lima/_disks"))];
        cfg.cache_dirs = vec![("npm".into(), home.join(".npm/_cacache"), "npm cache clean --force".into())];
        cfg.playwright_dir = Some(at("caches").unwrap().join("ms-playwright"));
        cfg.rustup_home = Some(home.join(".rustup"));
        cfg.gradle_dists = Some(home.join(".gradle/wrapper/dists"));
        cfg.node_dirs = vec![("nvm".into(), home.join(".nvm/versions/node"))];
        cfg.claude_versions = Some(home.join(".local/share/claude/versions"));
        cfg.claude_bin = Some(home.join(".local/bin/claude"));
        cfg.pyenv_versions = Some(home.join(".pyenv/versions"));
        cfg.ios_backups = at("ios-backups");
        cfg.model_dirs = vec![("Whisper".into(), home.join(".cache/whisper"))];
        cfg.ai_data = vec![("Claude Code".into(), home.join(".claude/projects"), "chats".into())];
        cfg.agent_temp_dirs = vec![("Claude Code".into(), home.join("tmp/claude"))];
        cfg.claude_sessions_dir = Some(home.join(".claude/sessions"));
        cfg.claude_desktop_dir = at("claude-app");
        Machine {
            _tmp: tmp,
            home,
            cfg,
            layout,
            pids: vec![],
            #[cfg(windows)]
            children: vec![],
        }
    }

    /// Everything of the full machine: see `fill`.
    pub fn full(layout: Layout) -> Machine {
        let mut m = Machine::empty(layout);
        m.fill();
        m
    }

    pub fn put(&self, rel: &str, bytes: usize) -> PathBuf {
        let p = self.home.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![7u8; bytes]).unwrap();
        p
    }

    pub fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.home.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }

    pub fn place(&self, what: &str) -> Option<String> {
        self.layout.place(what).map(String::from)
    }

    /// Everything in the home was last used in 2020.
    pub fn age(&self) {
        date(&self.home, Some("202001010000"));
    }

    /// Used now: the folder and everything in it.
    pub fn touch(&self, rel: &str) {
        date(&self.home.join(rel), None);
    }

    pub fn scan(&self) -> ScanReport {
        scan(&self.cfg, &[self.home.join("Developer")]).expect("scan")
    }

    /// A repo with one commit, in `Developer/<name>`.
    pub fn repo(&self, name: &str) -> PathBuf {
        let repo = self.home.join("Developer").join(name);
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join(".gitignore"), "node_modules/\ntarget/\n").unwrap();
        fs::write(repo.join("README"), "hi\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "init"]);
        repo
    }

    /// One of everything, some kept and some offered.
    pub fn fill(&mut self) {
        // Worktrees: one with work of its own and its build output, one with nothing in it.
        let app = self.repo("app");
        let feat = app.join(".claude/worktrees/feat");
        git(&app, &["worktree", "add", "-q", "-b", "feat", feat.to_str().unwrap()]);
        self.put("Developer/app/.claude/worktrees/feat/node_modules/pkg/index.js", 64 * 1024);
        self.put("Developer/app/.claude/worktrees/feat/notes.txt", 10);
        let done = app.join(".claude/worktrees/done");
        git(&app, &["worktree", "add", "-q", "-b", "done", done.to_str().unwrap()]);
        // Build folders: of an old repo, and of one worked on today.
        self.put("Developer/app/node_modules/pkg/index.js", 64 * 1024);
        self.repo("fresh");
        self.put("Developer/fresh/target/debug/x.o", 64 * 1024);

        // Tools' caches and versions.
        self.put(".npm/_cacache/blob", 8192);
        let pw = self.place("caches").unwrap() + "/ms-playwright";
        self.put(&format!("{pw}/chromium-100/x"), 4096);
        for t in ["stable-x", "nightly-x"] {
            self.put(&format!(".rustup/toolchains/{t}/bin/rustc"), 100);
        }
        self.write(".rustup/settings.toml", "default_toolchain = \"stable-x\"\n");
        let calls = self.home.join("rustup-calls");
        if cfg!(windows) {
            let fake = self.write("bin/rustup.cmd", &format!("@echo %* >> \"{}\"\r\n", calls.display()));
            self.cfg.rustup = Some(vec!["cmd".into(), "/c".into(), fake.to_string_lossy().into_owned()]);
        } else {
            let fake = self.write("bin/rustup", &format!("#!/bin/sh\necho \"$@\" >> '{}'\n", calls.display()));
            self.cfg.rustup = Some(vec!["/bin/sh".into(), fake.to_string_lossy().into_owned()]);
        }
        self.put(".gradle/wrapper/dists/gradle-8.10-bin/h/x", 100);
        for v in ["v16.2.0", "v22.1.0"] {
            self.put(&format!(".nvm/versions/node/{v}/bin/node"), 100);
        }
        self.write(".nvm/alias/default", "22\n");
        for v in ["2.1.1", "2.1.9"] {
            self.put(&format!(".local/share/claude/versions/{v}"), 100);
        }
        fs::create_dir_all(self.home.join(".local/bin")).unwrap();
        link(&self.home.join(".local/share/claude/versions/2.1.9"), &self.home.join(".local/bin/claude"));
        self.put(".pyenv/versions/3.9.0/bin/python", 100);

        // Android: an SDK with an NDK, a platform and an image an emulator boots from.
        let sdk = self.place("android-sdk").unwrap();
        self.write(&format!("{sdk}/ndk/26.1.10909125/source.properties"), "26.1.10909125");
        self.put(&format!("{sdk}/platforms/android-33/x"), 100);
        let img = "system-images/android-35/google_apis/arm64-v8a";
        self.write(&format!("{sdk}/{img}/package.xml"), "<x/>");
        self.put(&format!("{sdk}/{img}/system.img"), 64 * 1024);
        let avd = self.home.join(".android/avd/Pixel.avd");
        self.write(".android/avd/Pixel.avd/config.ini", &format!("AvdId=Pixel\navd.ini.displayname=Pixel\nimage.sysdir.1={img}/\n"));
        self.put(".android/avd/Pixel.avd/userdata-qemu.img", 32 * 1024);
        self.write(".android/avd/Pixel.ini", &format!("avd.ini.encoding=UTF-8\npath={}\n", avd.display()));

        // A virtual machine, a model, an agent's chats and its scratch folder.
        self.put(".colima/_lima/_disks/default/datadisk", 32 * 1024);
        self.put(".cache/whisper/large.pt", 32 * 1024);
        self.write(".claude/projects/a/chat.jsonl", "{}\n");
        self.put("tmp/claude/s/100000000001/scratchpad/old.txt", 100);

        // What only a Mac has: Xcode's folders, simulators and iPhone backups.
        if let Some(x) = self.place("xcode") {
            self.put(&format!("{x}/DerivedData/Old-abc/Build/x.o"), 8192);
            fs::create_dir_all(self.home.join(format!("{x}/iOS DeviceSupport/iPhone17,1 26.0 (23A1)"))).unwrap();
            fs::create_dir_all(self.home.join(format!("{x}/iOS DeviceSupport/iPhone17,1 27.1 (24B5)"))).unwrap();
            fs::create_dir_all(self.home.join(format!("{x}/Archives/2026-01-01/App 1.xcarchive/Products"))).unwrap();
        }
        if let Some(b) = self.place("ios-backups") {
            self.put(&format!("{b}/00008110-000A/Manifest.db"), 100);
        }
        if let Some(sim) = self.place("simctl") {
            self.simctl(&sim);
        }

        self.age();
        // Worked on today: a repo, and a toolchain a project pins.
        self.touch("Developer/fresh");
        if let Some(x) = self.place("xcode") {
            let newer = self.home.join(format!("{x}/iOS DeviceSupport/iPhone17,1 27.1 (24B5)"));
            date(&newer, Some("202101010000"));
        }
        self.write("Developer/fresh/rust-toolchain.toml", "[toolchain]\nchannel = \"stable\"\n");

        // Processes, last: what was aged above stays aged.
        self.session();
        #[cfg(target_os = "macos")]
        self.leftovers();
        std::thread::sleep(Duration::from_millis(300));
    }

    /// A fake simctl: one simulator shut down, one booted now, and one runtime.
    fn simctl(&mut self, rel: &str) {
        let sim = self.home.join(rel);
        let dev = |udid: &str, name: &str, state: &str, booted: &str| {
            let data = sim.join("Devices").join(udid).join("data");
            fs::create_dir_all(&data).unwrap();
            fs::write(sim.join("Devices").join(udid).join("device.plist"), "<plist/>").unwrap();
            json!({"udid": udid, "name": name, "state": state, "isAvailable": true, "dataPath": data,
                   "dataPathSize": 1000, "lastBootedAt": booted})
        };
        let rt = "com.apple.CoreSimulator.SimRuntime.iOS-27-0";
        let devices = json!({"devices": {rt: [dev("UDID-OLD", "iPhone Old", "Shutdown", "2020-01-01T00:00:00Z"), dev("UDID-ON", "iPhone Running", "Booted", &iso_now())]}});
        fs::write(sim.join("devices.json"), devices.to_string()).unwrap();
        let runtimes = json!({"FIXTURE-RT": {"identifier": "FIXTURE-RT", "runtimeIdentifier": rt, "version": "27.0", "deletable": true,
            "sizeBytes": 8_000_000_000u64, "state": "Ready", "path": sim.join("Runtimes/iOS 27.0.simruntime")}});
        fs::write(sim.join("runtimes.json"), runtimes.to_string()).unwrap();
        fs::create_dir_all(sim.join("Runtimes/iOS 27.0.simruntime")).unwrap();
        let script = sim.join("simctl");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nS='{}'\ncase \"$1 $2\" in\n  'list devices') cat \"$S/devices.json\" ;;\n  'runtime list') cat \"$S/runtimes.json\" ;;\n  *) echo \"$@\" >> \"$S/calls\" ;;\nesac\n",
                sim.display()
            ),
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        self.cfg.simctl = Some(vec![script.to_string_lossy().into_owned()]);
    }

    /// Starts `exe args…` through a shell that ends, so its parent is the system's first
    /// process, as a program left behind is. Returns its pid.
    #[cfg(unix)]
    pub fn start(&mut self, exe: &Path, args: &[&str]) -> i32 {
        let o = Command::new("/bin/sh")
            .args(["-c", "\"$0\" \"$@\" >/dev/null 2>&1 </dev/null & echo $!"])
            .arg(exe)
            .args(args)
            .output()
            .unwrap();
        let pid = String::from_utf8(o.stdout).unwrap().trim().parse().unwrap();
        self.pids.push(pid);
        pid
    }

    /// A program of this machine's own, by name: a link in its `bin` to `to`. On Windows a
    /// copy, `name.exe`: a process run through a link is named by what the link leads to.
    pub fn program(&self, name: &str, to: &str) -> PathBuf {
        let p = self.home.join("bin").join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
        if !p.exists() {
            if cfg!(windows) {
                fs::copy(to, &p).unwrap();
            } else {
                link(Path::new(to), &p);
            }
        }
        p
    }

    /// One of Windows's own programs.
    fn system32(exe: &str) -> String {
        format!(r"{}\System32\{exe}", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
    }

    /// A session of the Claude app idle for three days, working in a folder of its own, with
    /// an MCP server of its own, told by name, started under it.
    pub fn session(&mut self) -> i32 {
        let mcp = self.mcp();
        let script = if cfg!(windows) { format!(r#"start "" /b "{0}" /t 90 {1} & "{0}" /t 90 {2}"#, mcp.display(), signal(), signal()) } else { format!("'{0}' 90 & '{0}' 90; :", mcp.display()) };
        self.session_running(&script)
    }

    /// An MCP server by its name: a `sleep` called `fixture-mcp`, the seconds it runs its
    /// argument. On Windows a copy of `waitfor`, which waits `/t` seconds for a signal.
    pub fn mcp(&self) -> PathBuf {
        if cfg!(windows) { self.program("fixture-mcp", &Machine::system32("waitfor.exe")) } else { self.program("fixture-mcp", "/bin/sleep") }
    }

    /// Two processes no holder can name, as a script for `session_running`.
    pub fn two_sleeps() -> String {
        if cfg!(windows) { format!(r#"start "" /b waitfor /t 90 {} & waitfor /t 90 {}"#, signal(), signal()) } else { "sleep 90 & sleep 90; :".into() }
    }

    /// The same session, its process a shell running `script` (`cmd`'s on Windows).
    pub fn session_running(&mut self, script: &str) -> i32 {
        #[cfg(unix)]
        let pid = {
            let claude = self.program("claude", "/bin/sh");
            self.start(&claude, &["-c", script])
        };
        #[cfg(windows)]
        let pid = {
            use std::os::windows::process::CommandExt;
            use std::process::Stdio;
            let claude = self.program("claude", &Machine::system32("cmd.exe"));
            // No window of its own.
            let c = Command::new(&claude).raw_arg(format!("/d /s /c \"{script}\"")).creation_flags(0x0800_0000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let pid = c.id() as i32;
            self.children.push(c);
            self.pids.push(pid);
            pid
        };
        let cwd = self.home.join("Developer/notes");
        fs::create_dir_all(&cwd).unwrap();
        let v = json!({
            "pid": pid, "sessionId": SID, "cwd": cwd, "startedAt": now_ms(), "name": "Parser work",
            "entrypoint": "claude-desktop", "status": "idle", "statusUpdatedAt": now_ms() - 72 * 3_600_000,
        });
        self.write(&format!(".claude/sessions/{pid}.json"), &v.to_string());
        self.write(&format!(".claude/projects/p/{SID}.jsonl"), "{}\n");
        let app = self.place("claude-app").unwrap();
        let rec = json!({"cliSessionId": SID, "isArchived": false, "title": "Parser work"});
        self.write(&format!("{app}/claude-code-sessions/a/o/local_x.json"), &rec.to_string());
        pid
    }

    /// Programs left behind once what started them ended: an MCP server, a dev server, an
    /// agent's shell and an emulator.
    #[cfg(unix)]
    fn leftovers(&mut self) {
        let mcp = self.mcp();
        self.start(&mcp, &["90"]);
        let vite = self.program("vite", "/bin/sleep");
        self.start(&vite, &["90"]);
        let snap = self.write(".claude/shell-snapshots/snapshot-zsh.sh", "");
        self.start(Path::new("/bin/sh"), &["-c", "sleep 90; :", snap.to_str().unwrap()]);
        let qemu = self.program("qemu-system-aarch64", "/bin/sh");
        // Of an emulator not on the disk, so what is on the disk doesn't depend on the system's
        // processes.
        self.start(&qemu, &["-c", "sleep 90; :", "-avd", "Gone"]);
    }

    /// Whether `pid` is still one this machine started: its command line names this home.
    #[cfg(unix)]
    fn runs(&self, pid: i32) -> bool {
        let o = Command::new("ps").args(["-ww", "-o", "command=", "-p", &pid.to_string()]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).contains(&*self.home.to_string_lossy())
    }

    pub fn started(&self) -> &[i32] {
        &self.pids
    }

    /// Every resource of the scan that is this machine's: on its disk, or a process it started
    /// (a scan sees the whole computer's processes).
    pub fn mine<'a>(&self, r: &'a ScanReport) -> Vec<&'a Resource> {
        let every = r.worktrees.iter().chain(&r.items).chain(&r.processes).chain(&r.sessions);
        every
            .filter(|i| match &i.path {
                // A runtime is named by simctl's identifier, not by a folder.
                _ if i.kind == "sim-runtime" => i.key.starts_with("FIXTURE-") || i.name.contains("FIXTURE-") || i.path.as_ref().is_some_and(|p| p.starts_with("FIXTURE-")),
                Some(p) => p.starts_with(&self.home),
                None if i.kind == "proc-simulator" => i.key.starts_with("UDID-"),
                None => i.key.parse::<i32>().is_ok_and(|pid| self.pids.contains(&pid)),
            })
            .collect()
    }

    /// What the scan answered of each resource on the disk, by where it is, in an order that
    /// doesn't change: the kind, the name, the place under the home, the answer, and the codes
    /// of its holdings. Processes are left out: what a process is told by depends on the
    /// computer's whole process table, and their cases are tests of their own.
    pub fn answers(&self, r: &ScanReport) -> Value {
        let home = self.home.to_string_lossy().into_owned();
        // Whichever system's separator: the answers are the same on every one.
        let rel = |s: &str| s.replace(&home, "~").replace('\\', "/");
        let mut rows: Vec<Value> = self
            .mine(r)
            .into_iter()
            .filter(|i| !i.kind.starts_with("proc-"))
            .map(|i| {
                json!({
                    "kind": i.kind,
                    "name": rel(&i.name),
                    "where": i.path.as_ref().map(|p| rel(&p.to_string_lossy())).unwrap_or_default(),
                    "answer": i.outcome,
                    "holdings": i.holdings.iter().map(|b| b.code.clone()).collect::<Vec<_>>(),
                    "facts": i.facts.iter().map(|f| f.code.clone()).collect::<Vec<_>>(),
                })
            })
            .collect();
        rows.sort_by_key(|v| (v["kind"].to_string(), v["where"].to_string(), v["name"].to_string()));
        Value::Array(rows)
    }
}
