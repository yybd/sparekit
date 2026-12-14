//! What the machine knows about who is using a worktree: running processes (`lsof`),
//! running Claude Code processes (`~/.claude/sessions`), and the Claude desktop app's
//! lease registry (`git-worktrees.json`).
//!
//! The desktop registry is the app's private data, not a published interface. sparekit
//! reads it only at the schema version it was written against; any other version, or
//! a file it can't parse, falls back to the recency rule and the scan says so.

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

#[derive(Default)]
pub struct HostData {
    /// Canonical worktree path → lease.
    pub leases: HashMap<PathBuf, Lease>,
    pub claude_procs: Vec<ClaudeProc>,
    pub notes: Vec<String>,
    /// What was read, in plain words, for the scan's list of sources.
    pub sources: Vec<String>,
    pub desktop: crate::model::DesktopRegistry,
}

pub fn load(cfg: &Config) -> HostData {
    let mut h = HostData::default();
    h.desktop.state = "off".into();
    if let Some(dir) = &cfg.claude_desktop_dir {
        load_desktop(dir, &mut h);
    }
    if let Some(dir) = &cfg.claude_sessions_dir {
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
    let Ok(text) = fs::read_to_string(&file) else {
        h.sources.push("Claude desktop app's worktree registry: not on this machine".into());
        h.desktop.state = "absent".into();
        return;
    };
    let reg: Registry = match serde_json::from_str(&text) {
        Ok(r) => r,
        Err(e) => {
            h.notes.push(format!(
                "Couldn't read the Claude desktop app's worktree registry ({e}); \
                 its worktrees fall back to the recency rule."
            ));
            h.sources.push("Claude desktop app's worktree registry: unreadable".into());
            h.desktop.state = "unreadable".into();
            return;
        }
    };
    if reg.schema_version != Some(DESKTOP_SCHEMA) {
        h.notes.push(format!(
            "The Claude desktop app's worktree registry is at schema version {:?}; sparekit \
             reads version {DESKTOP_SCHEMA} only. Its worktrees fall back to the recency rule.",
            reg.schema_version
        ));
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
        });
    }
    out
}

/// Every process's working directory, from `lsof`. Err when lsof can't run: the caller
/// must then treat every worktree as possibly in use.
pub fn cwd_processes() -> Result<Vec<CwdProc>, String> {
    let out = Command::new("lsof")
        .args(["-n", "-P", "-w", "-d", "cwd", "-F", "pcn"])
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
