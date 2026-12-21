//! Stopping a quiet agent session. Every session here is a `sleep` the test started under the
//! name `claude`, with records written in a temp dir. No other process is ever signalled.
//!
//! Unix only until stage 9.6 (stopping a process) opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

use sparekit_core::AgentSession;
use sparekit_core::{scan, stop, stop_approved, Config};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

struct Fx {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    cfg: Config,
    pid: i32,
}

impl Drop for Fx {
    fn drop(&mut self) {
        if self.runs() {
            Command::new("kill").arg(self.pid.to_string()).status().ok();
        }
    }
}

const SID: &str = "0a0a0a0a-1111-4222-8333-444455556666";

impl Fx {
    /// A session of the Claude app that has been idle for three days.
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(tmp.path()).unwrap();
        for d in ["root", "bin", "claude/sessions", "claude/projects/p", "app/claude-code-sessions/a/o"] {
            fs::create_dir_all(base.join(d)).unwrap();
        }
        std::os::unix::fs::symlink("/bin/sleep", base.join("bin/claude")).unwrap();
        // Through a shell that ends: a session inside another agent's session, where these
        // tests may run, would count as a part of that one.
        let o = Command::new("/bin/sh").args(["-c", "\"$0\" 90 >/dev/null 2>&1 & echo $!"]).arg(base.join("bin/claude")).output().unwrap();
        let pid = String::from_utf8(o.stdout).unwrap().trim().parse().unwrap();
        let mut cfg = Config::isolated(base.join("state"));
        cfg.processes = true;
        cfg.measure_size = true;
        cfg.claude_sessions_dir = Some(base.join("claude/sessions"));
        cfg.claude_desktop_dir = Some(base.join("app"));
        let fx = Fx { _tmp: tmp, base, cfg, pid };
        fx.record("idle", 72, "claude-desktop");
        fx.in_app(false);
        fs::write(fx.talk(), "{}\n").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        fx
    }
    fn talk(&self) -> PathBuf {
        self.base.join(format!("claude/projects/p/{SID}.jsonl"))
    }
    fn record(&self, status: &str, hours: u64, from: &str) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64;
        let v = serde_json::json!({
            "pid": self.pid, "sessionId": SID, "cwd": self.base.join("root"), "startedAt": now, "name": "Parser work",
            "entrypoint": from, "status": status, "statusUpdatedAt": now - hours * 3_600_000,
        });
        fs::write(self.base.join(format!("claude/sessions/{}.json", self.pid)), v.to_string()).unwrap();
    }
    fn in_app(&self, archived: bool) {
        let v = serde_json::json!({"cliSessionId": SID, "isArchived": archived, "title": "Parser work"});
        fs::write(self.base.join("app/claude-code-sessions/a/o/local_x.json"), v.to_string()).unwrap();
    }
    fn look(&self) -> AgentSession {
        let r = scan(&self.cfg, &[self.base.join("root")]).unwrap();
        r.sessions.into_iter().find(|s| s.ses().pid == self.pid).expect("the session is listed")
    }
    fn why(&self) -> Vec<String> {
        let s = self.look();
        assert_eq!(s.removable, s.holdings.is_empty());
        s.holdings.into_iter().map(|b| b.code).collect()
    }
    /// This very `sleep`, by its folder of this test: never another program with its pid.
    fn runs(&self) -> bool {
        let o = Command::new("ps").args(["-ww", "-o", "command=", "-p", &self.pid.to_string()]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).contains(&*self.base.join("bin/claude").to_string_lossy())
    }
}

#[test]
fn only_a_quiet_session_that_can_come_back_is_offered() {
    let mut fx = Fx::new();
    let s = fx.look();
    assert!(s.removable, "{:?}", s.holdings);
    assert_eq!((s.kind.as_str(), s.ses().quiet_secs.unwrap() / 3600), ("proc-session", 72));

    fx.record("busy", 72, "claude-desktop");
    assert_eq!(fx.why(), ["session_busy"]);
    fx.record("a status of some later version", 72, "claude-desktop");
    assert_eq!(fx.why(), ["session_busy"]);
    fx.record("idle", 23, "claude-desktop");
    assert_eq!(fx.why(), ["session_recent"]);
    fx.cfg.session_quiet_hours = 12;
    assert_eq!(fx.why(), [""; 0]);
    fx.cfg.session_quiet_hours = 24;
    fx.record("idle", 72, "cli");
    assert_eq!(fx.why(), ["session_elsewhere"]);
    fx.record("idle", 72, "claude-desktop");
    fx.in_app(true);
    assert_eq!(fx.why(), ["session_elsewhere"]);
    fx.in_app(false);
    fs::remove_file(fx.talk()).unwrap();
    assert_eq!(fx.why(), ["session_unsaved"]);
    fs::write(fx.talk(), "{}\n").unwrap();
    fx.cfg.keep = vec![fx.base.join("root")];
    assert_eq!(fx.why(), ["kept_by_you"]);
    fx.cfg.keep.clear();
    // No record: shown, and no more.
    fs::remove_file(fx.base.join(format!("claude/sessions/{}.json", fx.pid))).unwrap();
    assert_eq!(fx.why(), ["session_no_record"]);
}

#[test]
fn only_a_person_stops_it_and_only_while_it_is_still_quiet() {
    let fx = Fx::new();
    let id = fx.look().id;
    let ids = std::slice::from_ref(&id);
    for via in ["mcp", "cli", "test"] {
        for dry in [true, false] {
            let r = &stop(&fx.cfg, ids, dry, via).unwrap()[0];
            assert_eq!(r.outcome, "refused", "{via}");
            assert!(r.token.is_none() && r.reason.as_deref().unwrap().contains("only a person"));
        }
    }
    let ok = stop(&fx.cfg, ids, true, "app").unwrap().remove(0);
    assert_eq!(ok.outcome, "would-stop", "{:?}", ok.reason);
    let yes = [(id.clone(), ok.token.unwrap())];
    assert_eq!(stop_approved(&fx.cfg, &yes, "mcp").unwrap()[0].outcome, "refused");

    // It was written to while the question was on the screen.
    fx.record("busy", 0, "claude-desktop");
    let r = stop_approved(&fx.cfg, &yes, "app").unwrap().remove(0);
    assert_eq!((r.outcome.as_str(), r.because[0].code.as_str()), ("refused", "session_busy"));
    fx.record("idle", 0, "claude-desktop");
    let r = stop_approved(&fx.cfg, &yes, "app").unwrap().remove(0);
    assert_eq!((r.outcome.as_str(), r.because[0].code.as_str()), ("refused", "session_recent"));
    assert!(fx.runs());

    fx.record("idle", 72, "claude-desktop");
    let r = stop_approved(&fx.cfg, &yes, "app").unwrap().remove(0);
    assert_eq!(r.outcome, "stopped", "{:?}", r.reason);
    assert!(!fx.runs());
    assert!(fx.talk().exists());
    let log = fs::read_dir(fx.base.join("state")).unwrap().flatten().filter_map(|e| fs::read_to_string(e.path()).ok()).collect::<String>();
    assert!(log.contains("\"stopped\"") && log.contains("proc-session"));
}
