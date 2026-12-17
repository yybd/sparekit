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
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DESKTOP_SCHEMA: u64 = 2;

/// One file a process has open. `cwd` is its path: the working folder itself when `fd` is
/// `cwd`, and the program it runs when `fd` is `txt`.
#[derive(Clone, Debug)]
pub struct CwdProc {
    pub pid: i32,
    pub command: String,
    pub cwd: PathBuf,
    pub fd: String,
}

impl CwdProc {
    /// sparekit looking around: this process, or another sparekit standing in a folder or
    /// reading it. One that runs *from* the folder is a program someone built there.
    pub fn ours(&self) -> bool {
        self.pid == std::process::id() as i32 || (self.command.starts_with("sparekit") && self.fd != "txt")
    }
}

/// The first process, sparekit's own aside, with something under `dir` open.
pub fn using<'a>(open: &'a [CwdProc], dir: &Path) -> Option<&'a CwdProc> {
    let real = canon(dir);
    open.iter().find(|p| (p.cwd.starts_with(dir) || p.cwd.starts_with(&real)) && !p.ours())
}

#[derive(Clone, Debug)]
pub struct ClaudeProc {
    pub pid: i32,
    pub cwd: PathBuf,
    pub name: Option<String>,
    pub session_id: Option<String>,
    /// What it says it is doing: `idle`, `busy`…
    pub status: Option<String>,
    /// Since when, in unix seconds.
    pub status_since: Option<u64>,
    pub started: Option<u64>,
    /// What it was opened from: `claude-desktop`, a terminal, an editor.
    pub entrypoint: Option<String>,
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
    /// The session's file is there and couldn't be read: it may be open.
    pub unread: bool,
}

/// A conversation that isn't archived, in an agent that lists them by folder.
#[derive(Clone, Debug)]
pub struct Thread {
    /// `codex`, `antigravity` or `cursor`.
    pub agent: &'static str,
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
    pub threads: Vec<Thread>,
    /// Records that are on this machine and couldn't be read. Each one may hold a session
    /// that uses a worktree, so while this isn't empty no worktree is offered for removal.
    pub unread: Vec<crate::model::Fact>,
    pub codex: crate::model::ChatRecord,
    pub antigravity: crate::model::ChatRecord,
    pub cursor: crate::model::ChatRecord,
}

impl HostData {
    /// Every agent's conversation list, as the report carries them.
    pub fn chats(&self) -> Vec<crate::model::ChatRecord> {
        vec![self.codex.clone(), self.antigravity.clone(), self.cursor.clone()]
    }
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
    for (agent, r) in [("codex", &mut h.codex), ("antigravity", &mut h.antigravity), ("cursor", &mut h.cursor)] {
        r.agent = agent.into();
        r.state = "off".into();
    }
    if let Some(dir) = &cfg.antigravity_dir {
        load_antigravity(dir, &mut h);
    }
    if let Some(dir) = &cfg.cursor_dir {
        load_cursor(dir, &mut h);
    }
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

type OpenFiles = Result<Vec<CwdProc>, String>;

thread_local! {
    /// None: every question asks `lsof` again. Some: one answer serves them all.
    static ONE_LOOK: RefCell<Option<Option<OpenFiles>>> = const { RefCell::new(None) };
}

/// While this is held, every check on this thread judges by the same look at the machine's
/// open files, taken when the first one asks. A scan holds one, and so does each recheck:
/// never across two items, or the second would be judged by what was true before the first.
pub struct OneLook(bool);

pub fn one_look() -> OneLook {
    ONE_LOOK.with(|s| {
        let mut s = s.borrow_mut();
        let outer = s.is_none();
        if outer {
            *s = Some(None);
        }
        OneLook(outer)
    })
}

impl Drop for OneLook {
    fn drop(&mut self) {
        if self.0 {
            ONE_LOOK.with(|s| *s.borrow_mut() = None);
        }
    }
}

fn looked() -> Option<OpenFiles> {
    ONE_LOOK.with(|s| s.borrow_mut().as_mut().map(|l| l.get_or_insert_with(|| lsof(&[])).clone()))
}

/// Every process's working directory, from `lsof`. Err when lsof can't run: the caller
/// must then treat every worktree as possibly in use.
pub fn cwd_processes() -> Result<Vec<CwdProc>, String> {
    match looked() {
        Some(all) => all.map(|v| v.into_iter().filter(|p| p.fd == "cwd").collect()),
        None => lsof(&["-d", "cwd"]),
    }
}

/// Every open file of every process, memory-mapped ones included; `cwd` is the file.
pub fn open_files() -> Result<Vec<CwdProc>, String> {
    looked().unwrap_or_else(|| lsof(&[]))
}

/// `lsof` can hang on a network disk that went away.
const LSOF_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

fn lsof(which: &[&str]) -> Result<Vec<CwdProc>, String> {
    let (status, text) = crate::util::run_within(Command::new("lsof").args(["-n", "-P", "-w"]).args(which).args(["-F", "pcfn"]), LSOF_LIMIT)
        .map_err(|e| format!("lsof: {e}"))?;
    // lsof exits 1 when some processes can't be read; the rest is still good. With no exit
    // code it was ended in the middle, and what it printed is not the whole list.
    if status.code().is_none() {
        return Err("lsof was ended before it finished".into());
    }
    if text.trim().is_empty() {
        return Err("lsof listed no processes".into());
    }
    Ok(parse_lsof(&text))
}

/// Only what has a path: sockets and pipes aren't anyone's folder.
fn parse_lsof(text: &str) -> Vec<CwdProc> {
    let mut list = Vec::new();
    let (mut pid, mut command, mut fd) = (0i32, String::new(), String::new());
    for line in text.lines() {
        let (tag, rest) = line.split_at(line.len().min(1));
        match tag {
            "p" => {
                pid = rest.parse().unwrap_or(0);
                command.clear();
            }
            "c" => command = rest.to_string(),
            "f" => fd = rest.to_string(),
            // The system's own files are most of the list, and nothing there is ever offered.
            "n" if pid > 0 && rest.starts_with('/') && (fd == "cwd" || !["/System/", "/usr/lib/", "/dev/"].iter().any(|d| rest.starts_with(d))) => list.push(CwdProc {
                pid,
                command: command.clone(),
                cwd: PathBuf::from(rest),
                fd: fd.clone(),
            }),
            _ => {}
        }
    }
    list
}

/// A query's rows. Opened read-only, and if that fails (the folder can't take a lock file)
/// as the file stands, without its write-ahead log: only when that log holds nothing. What
/// is in it and not yet in the file may be the one open conversation, so a file read without
/// it is not a list that was read.
fn rows(db: &Path, sql: &str) -> Option<Vec<serde_json::Value>> {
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
    run(format!("file:{p}?mode=ro")).or_else(|| {
        let waiting = match fs::metadata(format!("{p}-wal")) {
            Ok(m) => m.len() > 0,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if waiting { None } else { run(format!("file:{p}?immutable=1")) }
    })
}

/// The folder a `file://` address names.
fn file_uri(s: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let b = s.strip_prefix("file://")?.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    (out.first() == Some(&b'/')).then(|| PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Antigravity's app and its `agy` command each keep a `conversation_summaries.db`, with much
/// the same conversations in both. The rule is the one for Codex: an open conversation holds
/// the worktree it works in, and a list that is there and can't be read keeps every worktree.
///
/// The lists can disagree. One that marks a conversation archived is believed only while no
/// other list shows the conversation going on after it: a conversation archived in the app
/// and taken up again from the command is open.
fn load_antigravity(dir: &Path, h: &mut HostData) {
    let dbs: Vec<PathBuf> = ["antigravity", "antigravity-cli", "antigravity-ide"]
        .iter()
        .map(|d| dir.join(d).join("conversation_summaries.db"))
        // One that can't even be looked at is there, as far as this goes.
        .filter(|p| !matches!(fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
        .collect();
    let Some(first) = dbs.first() else {
        h.antigravity.state = "absent".into();
        return;
    };
    h.antigravity.path = Some(first.clone());
    let mut seen = HashMap::<String, (Vec<PathBuf>, String, Option<u64>)>::new();
    // For each conversation, when each list last saw it: the lists that call it archived, and
    // the ones that don't.
    let mut marks = HashMap::<String, (Vec<Option<u64>>, Vec<Option<u64>>)>::new();
    for db in &dbs {
        let mut here = Vec::new();
        let list = rows(
            db,
            "select conversation_id id, title, workspace_uris dirs, \
             cast(strftime('%s', last_modified_time) as integer) at from conversation_summaries",
        );
        let read = list.is_some_and(|list| {
            list.iter().all(|r| {
                let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let dirs = match text("dirs") {
                    "" => vec![],
                    d => match serde_json::from_str::<Option<Vec<String>>>(d) {
                        Ok(v) => v.unwrap_or_default(),
                        Err(_) => return false,
                    },
                };
                let at = r.get("at").and_then(|v| v.as_u64());
                here.push((text("id").to_string(), at));
                let e = seen.entry(text("id").into()).or_default();
                e.0.extend(dirs.iter().filter_map(|d| file_uri(d)).map(|d| canon(&d)));
                e.1 = if e.1.is_empty() { text("title").chars().take(80).collect() } else { std::mem::take(&mut e.1) };
                e.2 = e.2.max(at);
                true
            })
        });
        if !read {
            h.antigravity.state = "unreadable".into();
            h.antigravity.path = Some(db.clone());
            h.notes.push(format!(
                "Couldn't read Antigravity's conversation list ({}), so sparekit can't tell which \
                 worktrees its open conversations use: none is offered for removal.",
                crate::util::tilde(db)
            ));
            h.unread.push(unread("antigravity", "broken", ""));
            return;
        }
        // Kept in its search table. Without it every conversation counts as open.
        let done = "select conversation_id id from conversations_fts group by 1 having max(cast(archived as integer)) = 1";
        let done: std::collections::HashSet<String> =
            rows(db, done).unwrap_or_default().iter().filter_map(|r| Some(r.get("id")?.as_str()?.to_string())).collect();
        for (id, at) in here {
            let m = marks.entry(id.clone()).or_default();
            if done.contains(&id) { m.0.push(at) } else { m.1.push(at) }
        }
    }
    let archived = |id: &String| {
        let Some((done, open)) = marks.get(id) else { return false };
        let last = done.iter().flatten().max();
        // A time that can't be read may be after the archiving.
        !done.is_empty() && open.iter().all(|at| matches!((at, last), (Some(at), Some(last)) if at <= last))
    };
    h.antigravity.state = "read".into();
    h.antigravity.threads = seen.len();
    for (_, (mut dirs, title, at)) in seen.into_iter().filter(|(id, _)| !archived(id)) {
        h.antigravity.open += 1;
        dirs.sort();
        dirs.dedup();
        h.threads.extend(dirs.into_iter().map(|cwd| Thread { agent: "antigravity", cwd, title: title.clone(), updated_secs: at }));
    }
    h.sources.push(format!(
        "Antigravity's conversation list ({}): {} conversation(s), {} not archived",
        crate::util::tilde(first),
        h.antigravity.threads,
        h.antigravity.open
    ));
}

/// Cursor (called Grok Build since 2026-11-30) lists its chats in `composerHeaders`, and each
/// chat's own data names the worktree it works in, or keeps after its changes were applied.
/// The same rule again. A version that kept its chats another way has chats sparekit can't
/// place, which is a list that couldn't be read.
fn load_cursor(dir: &Path, h: &mut HostData) {
    let db = dir.join("User/globalStorage/state.vscdb");
    if matches!(fs::symlink_metadata(&db), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        h.cursor.state = "absent".into();
        return;
    }
    h.cursor.path = Some(db.clone());
    let table = rows(&db, "select name from sqlite_master where name = 'composerHeaders'");
    if table.as_ref().is_some_and(|t| t.is_empty()) {
        let kv = rows(&db, "select name from sqlite_master where name = 'cursorDiskKV'");
        let chats = match kv {
            Some(t) if t.is_empty() => Some(vec![]),
            Some(_) => rows(&db, "select 1 n from cursorDiskKV where key like 'composerData:%' limit 1"),
            None => None,
        };
        if chats.is_some_and(|c| c.is_empty()) {
            h.cursor.state = "read".into();
            h.sources.push(format!("Cursor's chat list ({}): no chats", crate::util::tilde(&db)));
            return;
        }
        h.cursor.state = "unreadable".into();
        h.notes.push(format!(
            "Cursor keeps its chats ({}) in a format sparekit doesn't read, so it can't tell which \
             worktrees its open chats use: none is offered for removal.",
            crate::util::tilde(&db)
        ));
        h.unread.push(unread("cursor", "version", ""));
        return;
    }
    // The data of a chat may be large: it is only taken apart when it names a worktree.
    let list = table.and_then(|_| {
        rows(
            &db,
            "select archived, cast(at / 1000 as integer) at, json_extract(head, '$.name') title, \
             json_extract(head, '$.workspaceIdentifier.uri.fsPath') dir, \
             json_extract(head, '$.isWorktree') and not coalesce(json_extract(head, '$.worktreeStartedReadOnly'), 0) wt, \
             json_extract(data, '$.gitWorktree.worktreePath') a, json_extract(data, '$.reservedWorktree.worktreePath') b \
             from (select h.isArchived archived, coalesce(h.lastUpdatedAt, h.createdAt) at, \
               cast(h.value as text) head, \
               case when instr(cast(k.value as text), 'orktreePath') then cast(k.value as text) end data \
               from composerHeaders h left join cursorDiskKV k on k.key = 'composerData:' || h.composerId)",
        )
    });
    let open = |r: &serde_json::Value| r.get("archived").and_then(|v| v.as_i64()).is_none_or(|a| a == 0);
    let text = |r: &serde_json::Value, k: &str| r.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    // One that works in a worktree and doesn't say which may work in any.
    let lost = |r: &serde_json::Value| {
        open(r) && r.get("wt").and_then(|v| v.as_i64()) == Some(1) && text(r, "a").is_none() && text(r, "b").is_none()
    };
    let Some(list) = list.filter(|l| !l.iter().any(lost)) else {
        h.cursor.state = "unreadable".into();
        h.notes.push(format!(
            "Couldn't read Cursor's chat list ({}), so sparekit can't tell which worktrees its \
             open chats use: none is offered for removal.",
            crate::util::tilde(&db)
        ));
        h.unread.push(unread("cursor", "broken", ""));
        return;
    };
    h.cursor.state = "read".into();
    h.cursor.threads = list.len();
    for r in list.iter().filter(|r| open(r)) {
        h.cursor.open += 1;
        let title = text(r, "title");
        // Cursor opens an empty chat in every folder by itself: that one holds nothing.
        let dir = text(r, "dir").filter(|_| title.is_some());
        let mut dirs: Vec<PathBuf> = [text(r, "a"), text(r, "b"), dir].into_iter().flatten().map(|d| canon(Path::new(&d))).collect();
        dirs.sort();
        dirs.dedup();
        h.threads.extend(dirs.into_iter().map(|cwd| Thread {
            agent: "cursor",
            cwd,
            title: title.as_deref().unwrap_or("").chars().take(80).collect(),
            updated_secs: r.get("at").and_then(|v| v.as_u64()),
        }));
    }
    h.sources.push(format!(
        "Cursor's chat list ({}): {} chat(s), {} not archived",
        crate::util::tilde(&db),
        h.cursor.threads,
        h.cursor.open
    ));
}

/// Codex keeps its threads in `state_<n>.sqlite` (private data, like the desktop registry).
/// A list that is there and can't be read keeps every worktree: one of its threads may work in it.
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
    let Some(rows) = rows(&db, sql) else {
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
        // An empty or unknown value doesn't say it is archived.
        if r.get("archived").and_then(|v| v.as_i64()).is_some_and(|a| a != 0) {
            continue;
        }
        let Some(cwd) = r.get("cwd").and_then(|v| v.as_str()) else { continue };
        h.threads.push(Thread {
            agent: "codex",
            cwd: canon(Path::new(cwd)),
            title: r.get("title").and_then(|v| v.as_str()).unwrap_or("").chars().take(80).collect(),
            updated_secs: r.get("updated_at").and_then(|v| v.as_u64()),
        });
    }
    h.codex.open = h.threads.iter().filter(|t| t.agent == "codex").count();
    h.sources.push(format!(
        "Codex's thread list ({}): {} thread(s), {} not archived",
        crate::util::tilde(&db),
        h.codex.threads,
        h.codex.open
    ));
}
