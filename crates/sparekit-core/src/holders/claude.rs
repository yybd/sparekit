//! Claude: Claude Code in a terminal, and the Claude desktop app.
//!
//! The desktop app's registry of worktrees (`git-worktrees.json`) is its private data, not a
//! published interface. sparekit reads it only at the schema version it was written against;
//! any other version, or a file it can't parse, keeps every worktree and the scan says so.

use super::{Child, Holder, Lease, Read, Records, Session, SessionInfo, State};
use crate::util::{canon, pid_alive};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Program: Claude Code, told by its program `claude` and its npm package
///   `@anthropic-ai/claude-code`.
/// Records: its sessions running now, one `<pid>.json` each (pid, cwd, sessionId, name, status,
///   statusUpdatedAt, startedAt, entrypoint), with no version of their own: the fields it knows
///   are read. A file whose pid no longer runs is skipped. A session is saved when its
///   `<sessionId>.jsonl` is in `projects` beside the sessions folder, and one started from the
///   desktop app is opened again by it. Where they are on each system is the platform's, not
///   written here.
/// Not read: the folder missing while a Claude Code of this user runs (elsewhere), a folder
///   that can't be opened (closed), a file that can't be parsed of a process that may still run
///   (broken, with the sessions read beside it). Missing while none runs is absent.
/// Processes under a session: its own look at a repo's history (`protocol.ext.allow=never` on
///   the command line) is Own; a command of its shell tool, run from a `shell-snapshots` file,
///   is Asked; the rest is Unknown.
/// Tested by: src/holders/mod.rs records_not_there_are_absent_and_broken_ones_are_unreadable;
///   src/holders/claude.rs claude_records_follow_the_config_dir;
///   tests/cases.rs claude_records_not_found_while_it_runs_are_unread;
///   tests/worktrees.rs running_claude_code_session_is_named;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered;
///   src/procs.rs a_quiet_session_is_told_from_one_with_work_in_it, a_shell_command_is_asked;
///   src/holders/shown.rs a_process_is_named_by_the_nearest_agent_or_app_above_it
pub const CODE: Holder = Holder {
    id: "claude",
    name: "Claude Code",
    programs: &["claude"],
    packages: &["@anthropic-ai/claude-code"],
    makes: super::Makes {
        repo_worktrees: Some(".claude/worktrees"),
        scratch: Some(|| crate::platform::temp().join(format!("claude-{}", crate::platform::uid()))),
        data: &[("Claude Code", ".claude/projects", "chats")],
        ..super::Makes::NONE
    },
    records: &[Records { what: "sessions", home: "", place: |cfg| cfg.claude_sessions_dir.clone(), read: read_sessions }],
    child: Some(child),
    ..Holder::NONE
};

/// Program: the Claude desktop app, told by its app name `Claude`; it has no program of its
///   own, and the Claude Code sessions it runs are Claude Code's.
/// Records: leases, its registry of the worktrees its sessions hold (`git-worktrees.json`),
///   read only at schemaVersion 2; a lease on a path that is gone is skipped. Each lease's
///   session is its `<id>.json` under `claude-code-sessions/<account>/<org>/` (title,
///   isArchived, lastActivityAt). Open, the same folders' `local_*.json` not archived, by their
///   cliSessionId. A lease holds however old it is: on the test Mac, 17 of 23 leased worktrees
///   hadn't been touched for over 7 days, which recent use alone would have offered. Where they
///   are on each system is the platform's, not written here.
/// Not read: a registry that can't be opened (closed), parsed (broken) or is at another
///   schema version (version, naming it); a lease whose session file is there and can't be read
///   is read and marked unread. Open sessions in a folder that can't be listed (closed), or a
///   session file that can't be parsed (broken).
/// Processes under a session: none, it runs no session processes of its own; the rest is
///   Unknown.
/// Tested by: src/holders/mod.rs records_not_there_are_absent_and_broken_ones_are_unreadable;
///   tests/worktrees.rs open_desktop_session_holds_its_worktree_however_old,
///   archived_desktop_session_releases_its_worktree, unknown_registry_schema_keeps_the_worktree,
///   a_desktop_session_file_that_cannot_be_read_keeps_its_worktree;
///   tests/safety.rs an_unknown_registry_version_keeps_the_worktree_however_old,
///   a_registry_that_is_there_and_cannot_be_opened_keeps_the_worktree;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const DESKTOP: Holder = Holder {
    id: "claude-desktop",
    name: "Claude desktop app",
    apps: &["Claude"],
    makes: super::Makes { data: &[("Claude", "{app}/Claude/vm_bundles", "app")], ..super::Makes::NONE },
    records: &[
        Records { what: "leases", home: "", place: |cfg| cfg.claude_desktop_dir.clone(), read: read_leases },
        Records { what: "open", home: "", place: |cfg| cfg.claude_desktop_dir.clone(), read: read_open },
    ],
    ..Holder::NONE
};

const DESKTOP_SCHEMA: u64 = 2;

/// What a process under a Claude Code session tells by its command line.
fn child(args: &[String]) -> Option<Child> {
    // A command of its shell tool, which runs from a snapshot of the user's shell.
    if args.iter().any(|a| a.contains("/shell-snapshots/")) {
        return Some(Child::Asked);
    }
    // Its own look at a repo's history, which it runs with this and a user doesn't.
    if args.iter().any(|a| a.contains("protocol.ext.allow=never")) {
        return Some(Child::Own);
    }
    None
}

/// The Claude Code sessions running now, one `<pid>.json` each.
fn read_sessions(dir: &Path) -> Read {
    match fs::read_dir(dir) {
        Ok(_) => {}
        // No list while Claude Code runs: it keeps it somewhere sparekit doesn't look.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return if claude_runs() { Read::unreadable(Some(dir.into()), "elsewhere") } else { Read::Absent };
        }
        Err(_) => return Read::unreadable(Some(dir.into()), "closed"),
    }
    let (procs, broken) = load_claude_procs(dir);
    let states: Vec<State> = procs.into_iter().map(State::Session).collect();
    if broken {
        return Read::Unreadable { place: Some(dir.into()), how: "broken", version: String::new(), read: states };
    }
    Read::Read { place: dir.into(), total: states.len(), open: states.len(), states }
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

/// The desktop app's registry of the worktrees its sessions hold.
fn read_leases(dir: &Path) -> Read {
    let file = dir.join("git-worktrees.json");
    let text = match fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Absent,
        // There and closed to us (permissions, a folder in its place) is not absent.
        Err(_) => return Read::unreadable(Some(file), "closed"),
    };
    let Ok(reg) = serde_json::from_str::<Registry>(&text) else { return Read::unreadable(Some(file), "broken") };
    if reg.schema_version != Some(DESKTOP_SCHEMA) {
        return Read::Unreadable { place: Some(file), how: "version", version: format!("{:?}", reg.schema_version), read: vec![] };
    }
    let session_dirs = session_dirs(dir);
    let mut leases: HashMap<PathBuf, Lease> = HashMap::new();
    for e in reg.worktrees.into_values() {
        let (Some(path), Some(id)) = (e.path, e.leased_by) else { continue };
        if !path.exists() {
            continue;
        }
        let (session, unread) = match find_session(&session_dirs, &id) {
            Ok(s) => (s, false),
            Err(()) => (None, true),
        };
        let path = canon(&path);
        leases.insert(path.clone(), Lease { holder: "", path, session_id: id, session, unread });
    }
    let open = leases.values().filter(|l| l.session.as_ref().is_some_and(|s| !s.archived)).count();
    Read::Read { place: file, total: leases.len(), open, states: leases.into_values().map(State::Lease).collect() }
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
/// has no process, and the user can still go back to it. Broken when one of their files
/// can't be read.
fn read_open(dir: &Path) -> Read {
    if super::missing(&dir.join("claude-code-sessions")) {
        return Read::Absent;
    }
    let mut out = Vec::new();
    for d in session_dirs(dir) {
        let Ok(rd) = fs::read_dir(&d) else { return Read::unreadable(Some(d), "closed") };
        for e in rd {
            let Ok(e) = e else { return Read::unreadable(Some(d), "closed") };
            let p = e.path();
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !name.starts_with("local_") || !name.ends_with(".json") {
                continue;
            }
            let Some(v) = fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
                return Read::unreadable(Some(p), "broken");
            };
            if v.get("isArchived").and_then(|x| x.as_bool()) == Some(true) {
                continue;
            }
            out.extend(v.get("cliSessionId").and_then(|x| x.as_str()).map(str::to_string));
        }
    }
    Read::Read { place: dir.into(), total: out.len(), open: out.len(), states: out.into_iter().map(State::Open).collect() }
}

/// Is the conversation on disk, where Claude Code reads it from to go on with it? Its
/// sessions folder is beside `projects`.
fn conversation_saved(sessions: &Path, id: &str) -> bool {
    if id.is_empty() || id.contains('/') || id.contains("..") {
        return false;
    }
    let Some(dir) = sessions.parent() else { return false };
    let Ok(all) = std::fs::read_dir(dir.join("projects")) else { return false };
    all.flatten().any(|e| std::fs::metadata(e.path().join(format!("{id}.jsonl"))).is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// The sessions running now, and whether the file of one that may be running is unreadable.
fn load_claude_procs(dir: &Path) -> (Vec<Session>, bool) {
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
        let session_id = v.get("sessionId").and_then(|x| x.as_str()).map(str::to_string);
        out.push(Session {
            holder: "",
            pid,
            cwd: canon(Path::new(cwd)),
            name: v.get("name").and_then(|x| x.as_str()).map(str::to_string),
            saved: conversation_saved(dir, session_id.as_deref().unwrap_or_default()),
            session_id,
            status: v.get("status").and_then(|x| x.as_str()).map(str::to_string),
            status_since: v.get("statusUpdatedAt").and_then(|x| x.as_u64()).map(|ms| ms / 1000),
            started: v.get("startedAt").and_then(|x| x.as_u64()).map(|ms| ms / 1000),
            // Opened from the app, it is opened again by the app when written to.
            reopened_by: (v.get("entrypoint").and_then(|x| x.as_str()) == Some("claude-desktop")).then_some("claude-desktop"),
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
