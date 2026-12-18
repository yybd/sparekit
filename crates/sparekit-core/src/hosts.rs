//! What the machine knows about who is using a worktree: running processes (`lsof`), and
//! what each agent's own records say (`agents`), gathered into one `HostData`.

use crate::config::Config;
use crate::util::canon;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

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

pub use crate::agents::claude::open_desktop_sessions;
pub use crate::agents::Thread;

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
    /// Every agent's conversation list, as the report carries them.
    pub chats: Vec<crate::model::ChatRecord>,
}

pub fn load(cfg: &Config) -> HostData {
    let mut h = HostData::default();
    h.desktop.state = "off".into();
    crate::agents::claude::load_leases(cfg, &mut h);
    let lists = crate::agents::lists(&cfg.chat_dirs);
    h.chats = lists.records;
    h.threads = lists.threads;
    h.notes.extend(lists.notes);
    h.sources.extend(lists.sources);
    h.unread.extend(lists.unread);
    crate::agents::claude::load_running(cfg, &mut h);
    h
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
