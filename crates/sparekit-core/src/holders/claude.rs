//! Claude: Claude Code in a terminal, and the Claude desktop app.
//!
//! The desktop app's registry of worktrees (`git-worktrees.json`) is its private data, not a
//! published interface. sparekit reads it only at the schema version it was written against;
//! any other version, or a file it can't parse, keeps every worktree and the scan says so.

use super::Holder;
use crate::config::Config;
use crate::hosts::{ClaudeProc, HostData, Lease, SessionInfo};
use crate::model::Fact;
use crate::util::{canon, pid_alive};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const CODE: Holder = Holder {
    id: "claude",
    name: "Claude Code",
    programs: &["claude"],
    packages: &["@anthropic-ai/claude-code"],
    data: &[("Claude Code", ".claude/projects", "chats")],
    running: Some(load_running),
    scratch: Some(|| crate::platform::temp().join(format!("claude-{}", crate::platform::uid()))),
    ..Holder::NONE
};

pub const DESKTOP: Holder = Holder {
    id: "claude-desktop",
    name: "Claude desktop app",
    apps: &["Claude"],
    data: &[("Claude", "{app}/Claude/vm_bundles", "app")],
    registry: Some(load_leases),
    idle: Some(open_desktop_sessions),
    ..Holder::NONE
};

const DESKTOP_SCHEMA: u64 = 2;

/// A record of Claude's sessions that is on the machine and couldn't be read.
fn unread(which: &str, how: &str, version: &str) -> Fact {
    Fact::new(&format!("unread_{which}"), &[("how", how.to_string()), ("v", version.to_string())])
}

/// The desktop app's leases into `h`.
pub fn load_leases(cfg: &Config, h: &mut HostData) {
    if let Some(dir) = &cfg.claude_desktop_dir {
        load_desktop(dir, h);
    }
}

/// The Claude Code sessions running now into `h`.
pub fn load_running(cfg: &Config, h: &mut HostData) {
    if let Some(dir) = &cfg.claude_sessions_dir {
        match fs::read_dir(dir) {
            Ok(_) => {}
            // No list while Claude Code runs: it keeps it somewhere sparekit doesn't look.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if claude_runs() {
                    h.notes.push(format!(
                        "Claude Code is running and its list of sessions isn't at {}: no worktree is offered for removal.",
                        crate::util::tilde(dir)
                    ));
                    h.unread.push(unread("sessions", "elsewhere", ""));
                }
            }
            Err(e) => {
                h.notes.push(format!("Couldn't open the list of running Claude Code sessions ({e}): no worktree is offered for removal."));
                h.unread.push(unread("sessions", "closed", ""));
            }
        }
        let (procs, broken) = load_claude_procs(dir);
        h.claude_procs = procs;
        if broken {
            h.notes.push("Couldn't read the file of a running Claude Code session: no worktree is offered for removal.".into());
            h.unread.push(unread("sessions", "broken", ""));
        }
        h.sources.push(format!(
            "Running Claude Code sessions ({}): {} found",
            crate::util::tilde(dir),
            h.claude_procs.len()
        ));
    }
}

/// Whether a Claude Code of this user's runs now. Not being able to tell counts as yes.
fn claude_runs() -> bool {
    let me = crate::platform::uid();
    let Ok(all) = crate::platform::processes() else { return true };
    all.iter().filter(|p| p.uid == me && !p.ended && !p.contained).any(|p| {
        let args: Vec<String> = p.command.split_whitespace().skip(1).map(String::from).collect();
        crate::holders::agent(&p.name, &args) == Some("Claude Code")
    })
}

/// Where Claude Code keeps its records: `CLAUDE_CONFIG_DIR` when it is set.
pub fn config_dir(home: &Path) -> PathBuf {
    config_dir_from(home, std::env::var_os("CLAUDE_CONFIG_DIR"))
}

fn config_dir_from(home: &Path, set: Option<std::ffi::OsString>) -> PathBuf {
    set.filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".claude"))
}

#[derive(Deserialize)]
struct Registry {
    #[serde(rename = "schemaVersion")]
    schema_version: Option<u64>,
    #[serde(default)]
    worktrees: HashMap<String, RegEntry>,
}

#[derive(Deserialize)]
struct RegEntry {
    path: Option<PathBuf>,
    #[serde(rename = "leasedBy")]
    leased_by: Option<String>,
}

fn load_desktop(dir: &Path, h: &mut HostData) {
    let file = dir.join("git-worktrees.json");
    let text = match fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            h.sources.push("Claude desktop app's worktree registry: not on this machine".into());
            h.desktop.state = "absent".into();
            return;
        }
        // There and closed to us (permissions, a folder in its place) is not absent.
        Err(e) => {
            h.notes.push(format!(
                "Couldn't open the Claude desktop app's worktree registry ({e}), so sparekit \
                 can't tell which worktrees its open sessions use: none is offered for removal."
            ));
            h.sources.push("Claude desktop app's worktree registry: unreadable".into());
            h.desktop.state = "unreadable".into();
            h.unread.push(unread("desktop", "closed", ""));
            return;
        }
    };
    let reg: Registry = match serde_json::from_str(&text) {
        Ok(r) => r,
        Err(e) => {
            h.notes.push(format!(
                "Couldn't read the Claude desktop app's worktree registry ({e}), so sparekit \
                 can't tell which worktrees its open sessions use: none is offered for removal."
            ));
            h.unread.push(unread("desktop", "broken", ""));
            h.sources.push("Claude desktop app's worktree registry: unreadable".into());
            h.desktop.state = "unreadable".into();
            return;
        }
    };
    if reg.schema_version != Some(DESKTOP_SCHEMA) {
        h.notes.push(format!(
            "The Claude desktop app's worktree registry is at schema version {:?}; sparekit \
             reads version {DESKTOP_SCHEMA} only, so it can't tell which worktrees its open \
             sessions use: none is offered for removal until sparekit reads this version.",
            reg.schema_version
        ));
        h.unread.push(unread("desktop", "version", &format!("{:?}", reg.schema_version)));
        h.sources.push("Claude desktop app's worktree registry: unknown version, not used".into());
        h.desktop.state = "unknown-version".into();
        return;
    }
    let session_dirs = session_dirs(dir);
    for e in reg.worktrees.into_values() {
        let (Some(path), Some(id)) = (e.path, e.leased_by) else { continue };
        if !path.exists() {
            continue;
        }
        let (session, unread) = match find_session(&session_dirs, &id) {
            Ok(s) => (s, false),
            Err(()) => (None, true),
        };
        h.leases.insert(
            canon(&path),
            Lease {
                session_id: id,
                session,
                unread,
            },
        );
    }
    let open = h
        .leases
        .values()
        .filter(|l| l.session.as_ref().is_some_and(|s| !s.archived))
        .count();
    h.sources.push(format!(
        "Claude desktop app's worktree registry ({}): {} worktree(s) leased, {open} by open sessions",
        crate::util::tilde(&file),
        h.leases.len()
    ));
    h.desktop = crate::model::DesktopRegistry {
        state: "read".into(),
        path: Some(file.clone()),
        leased: h.leases.len(),
        open,
    };
}

/// `claude-code-sessions/<account>/<org>/` folders, each holding `local_<id>.json`.
fn session_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(a) = fs::read_dir(dir.join("claude-code-sessions")) else { return out };
    for x in a.flatten() {
        let Ok(b) = fs::read_dir(x.path()) else { continue };
        for y in b.flatten() {
            if y.path().is_dir() {
                out.push(y.path());
            }
        }
    }
    out
}

/// The session with this id. None when there is no file for it; an error when there is one
/// that can't be read.
fn find_session(dirs: &[PathBuf], id: &str) -> Result<Option<SessionInfo>, ()> {
    if id.contains('/') || id.contains("..") {
        return Ok(None);
    }
    let mut broken = false;
    for d in dirs {
        let f = d.join(format!("{id}.json"));
        let text = match fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) => {
                broken |= e.kind() != std::io::ErrorKind::NotFound;
                continue;
            }
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            broken = true;
            continue;
        };
        return Ok(Some(SessionInfo {
            title: v.get("title").and_then(|t| t.as_str()).map(str::to_string),
            archived: v.get("isArchived").and_then(|t| t.as_bool()).unwrap_or(false),
            last_activity_ms: v
                .get("lastActivityAt")
                .and_then(|t| t.as_f64())
                .map(|f| f as u64),
        }));
    }
    if broken { Err(()) } else { Ok(None) }
}

/// The Claude Code ids of the desktop app's sessions that aren't archived: an idle session
/// has no process, and the user can still go back to it. An error when one of their files
/// can't be read. No desktop app is no ids.
pub fn open_desktop_sessions(cfg: &Config) -> Result<HashSet<String>, ()> {
    let mut out = HashSet::new();
    let Some(dir) = &cfg.claude_desktop_dir else { return Ok(out) };
    for d in session_dirs(dir) {
        for e in fs::read_dir(d).map_err(|_| ())? {
            let p = e.map_err(|_| ())?.path();
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !name.starts_with("local_") || !name.ends_with(".json") {
                continue;
            }
            let text = fs::read_to_string(&p).map_err(|_| ())?;
            let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| ())?;
            if v.get("isArchived").and_then(|x| x.as_bool()) == Some(true) {
                continue;
            }
            out.extend(v.get("cliSessionId").and_then(|x| x.as_str()).map(str::to_string));
        }
    }
    Ok(out)
}

/// The sessions running now, and whether the file of one that may be running is unreadable.
fn load_claude_procs(dir: &Path) -> (Vec<ClaudeProc>, bool) {
    let (mut out, mut broken) = (Vec::new(), false);
    let Ok(rd) = fs::read_dir(dir) else { return (out, false) };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        // `<pid>.json`. One of a process that has ended says nothing about now.
        let stem = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<i32>().ok());
        let read = fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        let Some(v) = read else {
            broken |= p.exists() && stem.is_none_or(pid_alive);
            continue;
        };
        let (Some(pid), Some(cwd)) = (
            v.get("pid").and_then(|x| x.as_i64()),
            v.get("cwd").and_then(|x| x.as_str()),
        ) else {
            continue;
        };
        let pid = pid as i32;
        if !pid_alive(pid) {
            continue;
        }
        out.push(ClaudeProc {
            pid,
            cwd: canon(Path::new(cwd)),
            name: v.get("name").and_then(|x| x.as_str()).map(str::to_string),
            session_id: v.get("sessionId").and_then(|x| x.as_str()).map(str::to_string),
            status: v.get("status").and_then(|x| x.as_str()).map(str::to_string),
            status_since: v.get("statusUpdatedAt").and_then(|x| x.as_u64()).map(|ms| ms / 1000),
            started: v.get("startedAt").and_then(|x| x.as_u64()).map(|ms| ms / 1000),
            entrypoint: v.get("entrypoint").and_then(|x| x.as_str()).map(str::to_string),
        });
    }
    (out, broken)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_records_follow_the_config_dir() {
        let home = Path::new("/home/me");
        assert_eq!(config_dir_from(home, None), home.join(".claude"));
        assert_eq!(config_dir_from(home, Some("".into())), home.join(".claude"));
        assert_eq!(config_dir_from(home, Some("/elsewhere/claude".into())), Path::new("/elsewhere/claude"));
    }
}
