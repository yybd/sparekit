//! What the machine knows about who is using a worktree: running processes (`lsof`),
//! running Claude Code processes (`~/.claude/sessions`), and the Claude desktop app's
//! lease registry (`git-worktrees.json`).
//!
//! The desktop registry is the app's private data, not a published interface. sparekit
//! reads it only at the schema version it was written against; any other version, or
//! a file it can't parse, keeps every worktree (`unread`) and the scan says so.

use crate::config::Config;
use crate::util::{canon, pid_alive};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DESKTOP_SCHEMA: u64 = 2;

#[derive(Clone, Debug)]
pub struct CwdProc {
    pub pid: i32,
    pub command: String,
    pub cwd: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ClaudeProc {
    pub pid: i32,
    pub cwd: PathBuf,
    pub name: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub title: Option<String>,
    pub archived: bool,
    pub last_activity_ms: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Lease {
    pub session_id: String,
    pub session: Option<SessionInfo>,
}

/// A Codex thread that isn't archived.
#[derive(Clone, Debug)]
pub struct CodexThread {
    pub cwd: PathBuf,
    pub title: String,
    pub updated_secs: Option<u64>,
}

#[derive(Default)]
pub struct HostData {
    /// Canonical worktree path → lease.
    pub leases: HashMap<PathBuf, Lease>,
    pub claude_procs: Vec<ClaudeProc>,
    pub notes: Vec<String>,
    /// What was read, in plain words, for the scan's list of sources.
    pub sources: Vec<String>,
    pub desktop: crate::model::DesktopRegistry,
    pub codex_threads: Vec<CodexThread>,
    /// Records that are on this machine and couldn't be read. Each one may hold a session
    /// that uses a worktree, so while this isn't empty no worktree is offered for removal.
    pub unread: Vec<crate::model::Fact>,
    pub codex: crate::model::CodexRecord,
}

/// A record of sessions that is on the machine and couldn't be read.
fn unread(which: &str, how: &str, version: &str) -> crate::model::Fact {
    crate::model::Fact::new(&format!("unread_{which}"), &[("how", how.to_string()), ("v", version.to_string())])
}

pub fn load(cfg: &Config) -> HostData {
    let mut h = HostData::default();
    h.desktop.state = "off".into();
    if let Some(dir) = &cfg.claude_desktop_dir {
        load_desktop(dir, &mut h);
    }
    h.codex.state = "off".into();
    if let Some(dir) = &cfg.codex_dir {
        load_codex(dir, &mut h);
    }
    if let Some(dir) = &cfg.claude_sessions_dir {
        if let Err(e) = fs::read_dir(dir) {
            if e.kind() != std::io::ErrorKind::NotFound {
                h.notes.push(format!("Couldn't open the list of running Claude Code sessions ({e}): no worktree is offered for removal."));
                h.unread.push(unread("sessions", "closed", ""));
            }
        }
        h.claude_procs = load_claude_procs(dir);
        h.sources.push(format!(
            "Running Claude Code sessions ({}): {} found",
            crate::util::tilde(dir),
            h.claude_procs.len()
        ));
    }
    h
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
        let session = find_session(&session_dirs, &id);
        h.leases.insert(
            canon(&path),
            Lease {
                session_id: id,
                session,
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

fn find_session(dirs: &[PathBuf], id: &str) -> Option<SessionInfo> {
    if id.contains('/') || id.contains("..") {
        return None;
    }
    for d in dirs {
        let f = d.join(format!("{id}.json"));
        let Ok(text) = fs::read_to_string(&f) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        return Some(SessionInfo {
            title: v.get("title").and_then(|t| t.as_str()).map(str::to_string),
            archived: v.get("isArchived").and_then(|t| t.as_bool()).unwrap_or(false),
            last_activity_ms: v
                .get("lastActivityAt")
                .and_then(|t| t.as_f64())
                .map(|f| f as u64),
        });
    }
    None
}

fn load_claude_procs(dir: &Path) -> Vec<ClaudeProc> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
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
        });
    }
    out
}

/// Every process's working directory, from `lsof`. Err when lsof can't run: the caller
/// must then treat every worktree as possibly in use.
pub fn cwd_processes() -> Result<Vec<CwdProc>, String> {
    lsof(&["-d", "cwd"])
}

/// Every open file of every process, memory-mapped ones included; `cwd` is the file.
pub fn open_files() -> Result<Vec<CwdProc>, String> {
    lsof(&[])
}

fn lsof(which: &[&str]) -> Result<Vec<CwdProc>, String> {
    let out = Command::new("lsof")
        .args(["-n", "-P", "-w"])
        .args(which)
        .args(["-F", "pcn"])
        .output()
        .map_err(|e| format!("can't run lsof: {e}"))?;
    // lsof exits 1 when some processes can't be read; the rest is still good.
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        return Err(format!(
            "lsof listed no processes: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut list = Vec::new();
    let (mut pid, mut command) = (0i32, String::new());
    for line in text.lines() {
        let (tag, rest) = line.split_at(line.len().min(1));
        match tag {
            "p" => {
                pid = rest.parse().unwrap_or(0);
                command.clear();
            }
            "c" => command = rest.to_string(),
            "n" if pid > 0 => list.push(CwdProc {
                pid,
                command: command.clone(),
                cwd: PathBuf::from(rest),
            }),
            _ => {}
        }
    }
    Ok(list)
}

/// Codex keeps its threads in `state_<n>.sqlite` (private data, like the desktop registry).
/// Read with the system's `sqlite3`, read-only; if the open fails (the folder can't take a
/// lock file), read the file as it stands, without its write-ahead log. A list that is
/// there and can't be read keeps every worktree: one of its threads may work in it.
fn load_codex(dir: &Path, h: &mut HostData) {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            h.codex.state = "absent".into();
            return;
        }
        Err(e) => {
            h.codex.state = "unreadable".into();
            h.notes.push(format!("Couldn't open Codex's data folder ({e}): no worktree is offered for removal."));
            h.unread.push(unread("codex", "closed", ""));
            return;
        }
    };
    let newest = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let v: u32 = n.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((v, e.path()))
        })
        .max_by_key(|(v, _)| *v);
    let Some((_, db)) = newest else {
        h.codex.state = "absent".into();
        return;
    };
    h.codex.path = Some(db.clone());
    let sql = "select cwd, title, updated_at, archived from threads";
    let run = |uri: String| -> Option<Vec<serde_json::Value>> {
        let out = Command::new("sqlite3").args(["-readonly", "-json", &uri, sql]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        if text.trim().is_empty() {
            return Some(vec![]);
        }
        serde_json::from_str(&text).ok()
    };
    let p = db.to_string_lossy();
    let rows = run(format!("file:{p}?mode=ro")).or_else(|| run(format!("file:{p}?immutable=1")));
    let Some(rows) = rows else {
        h.codex.state = "unreadable".into();
        h.notes.push(format!(
            "Couldn't read Codex's thread list ({}), so sparekit can't tell which worktrees its \
             open threads use: none is offered for removal.",
            crate::util::tilde(&db)
        ));
        h.unread.push(unread("codex", "broken", ""));
        return;
    };
    h.codex.state = "read".into();
    h.codex.threads = rows.len();
    for r in rows {
        if r.get("archived").and_then(|v| v.as_i64()) != Some(0) {
            continue;
        }
        let Some(cwd) = r.get("cwd").and_then(|v| v.as_str()) else { continue };
        h.codex_threads.push(CodexThread {
            cwd: canon(Path::new(cwd)),
            title: r.get("title").and_then(|v| v.as_str()).unwrap_or("").chars().take(80).collect(),
            updated_secs: r.get("updated_at").and_then(|v| v.as_u64()),
        });
    }
    h.codex.open = h.codex_threads.len();
    h.sources.push(format!(
        "Codex's thread list ({}): {} thread(s), {} not archived",
        crate::util::tilde(&db),
        h.codex.threads,
        h.codex.open
    ));
}
