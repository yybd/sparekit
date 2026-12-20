//! What the machine knows about who is using a worktree: running processes (`lsof`), and
//! what each agent's own records say (`agents`), gathered into one `HostData`.

use crate::config::Config;
use crate::util::canon;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use crate::platform::Open as CwdProc;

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
    open.iter().find(|p| (crate::util::inside(&p.cwd, dir) || crate::util::inside(&p.cwd, &real)) && !p.ours())
}

pub use crate::holders::{Lease, Session, Thread};

#[derive(Default)]
pub struct HostData {
    /// Canonical worktree path → the session that holds it.
    pub leases: HashMap<PathBuf, Lease>,
    /// Every holder's sessions running now.
    pub sessions: Vec<Session>,
    /// The ids of sessions open in an app, running or not.
    pub open: std::collections::HashSet<String>,
    /// A list of sessions open in an app is there and couldn't be read: any may be open.
    pub open_unread: bool,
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
    /// Every place of records and how reading it went: the holder's name, what they are,
    /// and `read`, `absent` (not there, or no place for them here) or `unread`.
    pub looked: Vec<crate::modules::Looked>,
}

/// Every holder's records, read into states. What reading came to is decided here, the
/// same for every holder: a holder only says what it found.
pub fn load(cfg: &Config) -> HostData {
    let mut h = HostData::default();
    h.desktop.state = "off".into();
    for a in crate::holders::every() {
        for r in a.records {
            let looked = |state: &'static str| crate::modules::Looked { holder: a.id, name: a.name, what: r.what, state, ..Default::default() };
            let Some(place) = (r.place)(cfg) else {
                h.looked.push(looked("absent"));
                if r.what == "chats" {
                    h.chats.push(crate::model::ChatRecord { agent: a.id.into(), name: a.name.into(), state: "off".into(), ..Default::default() });
                }
                continue;
            };
            let read = (r.read)(&place);
            let l = match &read {
                crate::holders::Read::Absent => looked("absent"),
                crate::holders::Read::Unreadable { how, version, read, .. } => {
                    crate::modules::Looked { how, version: version.clone(), states: read.len(), ..looked("unread") }
                }
                crate::holders::Read::Read { states, .. } => crate::modules::Looked { states: states.len(), ..looked("read") },
            };
            h.looked.push(l);
            take(&mut h, a, r.what, &place, read);
        }
    }
    h
}

/// The code of the holding that records of this kind, unread, give.
fn unread_code(what: &str) -> &'static str {
    match what {
        "sessions" => "unread_sessions",
        "leases" => "unread_desktop",
        _ => "unread_chat",
    }
}

/// What a holder's records of `what` say, into `h`.
fn take(h: &mut HostData, a: &'static crate::holders::Holder, what: &str, place: &Path, read: crate::holders::Read) {
    use crate::holders::{Read, State};
    use crate::util::tilde;
    let name = a.name;
    let mut chat = crate::model::ChatRecord { agent: a.id.into(), name: name.into(), state: "absent".into(), ..Default::default() };
    let put = |h: &mut HostData, states: Vec<State>| {
        for st in states {
            match st {
                State::Session(mut s) => {
                    s.holder = a.id;
                    h.sessions.push(s);
                }
                State::Lease(mut l) => {
                    l.holder = a.id;
                    h.leases.insert(l.path.clone(), l);
                }
                State::Conversation(t) => {
                    h.threads.push(Thread { agent: a.id, cwd: t.cwd, title: t.title.chars().take(80).collect(), updated_secs: t.at })
                }
                State::Open(id) => {
                    h.open.insert(id);
                }
            }
        }
    };
    match read {
        Read::Absent => match what {
            "leases" => {
                h.sources.push(format!("{name}'s worktree registry: not on this machine"));
                h.desktop.state = "absent".into();
            }
            "sessions" => h.sources.push(format!("Running {name} sessions ({}): 0 found", tilde(place))),
            _ => {}
        },
        Read::Unreadable { place: at, how, version, read } => {
            put(h, read);
            if what == "open" {
                h.open_unread = true;
            } else {
                let shown = at.as_deref().map(tilde).unwrap_or_default();
                let records = match what {
                    "sessions" => "list of sessions",
                    "leases" => "worktree registry",
                    _ => "conversation list",
                };
                let said = match how {
                    "version" if version.is_empty() => format!("{name} keeps its {records} ({shown}) in a format sparekit doesn't read"),
                    "version" => format!("{name}'s {records} ({shown}) is at schema version {version}, which sparekit doesn't read"),
                    "closed" => format!("Couldn't open {name}'s {records} ({shown})"),
                    "elsewhere" => format!("{name} is running and its {records} isn't at {shown}"),
                    _ => format!("Couldn't read {name}'s {records} ({shown})"),
                };
                h.notes.push(format!("{said}, so sparekit can't tell which worktrees its sessions use: none is offered for removal."));
                let mut args = vec![("agent", name.to_string()), ("how", how.to_string())];
                if what != "chats" {
                    args.push(("v", version.clone()));
                }
                h.unread.push(crate::model::Fact::new(unread_code(what), &args));
                match what {
                    "leases" => {
                        h.desktop.state = if how == "version" { "unknown-version" } else { "unreadable" }.into();
                        h.sources.push(format!("{name}'s worktree registry: {}", if how == "version" { "unknown version, not used" } else { "unreadable" }));
                    }
                    "chats" => {
                        chat.state = "unreadable".into();
                        chat.path = at;
                    }
                    "sessions" => h.sources.push(format!("Running {name} sessions ({}): {} found", tilde(place), h.sessions.len())),
                    _ => {}
                }
            }
        }
        Read::Read { place: at, total, open, states } => {
            put(h, states);
            match what {
                "sessions" => h.sources.push(format!("Running {name} sessions ({}): {total} found", tilde(place))),
                "leases" => {
                    h.sources.push(format!("{name}'s worktree registry ({}): {total} worktree(s) leased, {open} by open sessions", tilde(&at)));
                    h.desktop = crate::model::DesktopRegistry { state: "read".into(), path: Some(at), leased: total, open };
                }
                "chats" => {
                    h.sources.push(format!("{name}'s conversation list ({}): {total} conversation(s), {open} not archived", tilde(&at)));
                    (chat.state, chat.threads, chat.open, chat.path) = ("read".into(), total, open, Some(at));
                }
                _ => {}
            }
        }
    }
    if what == "chats" {
        h.chats.push(chat);
    }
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
    ONE_LOOK.with(|s| s.borrow_mut().as_mut().map(|l| l.get_or_insert_with(|| crate::platform::open_files(false)).clone()))
}

/// Every process's working directory, from `lsof`. Err when lsof can't run: the caller
/// must then treat every worktree as possibly in use.
pub fn cwd_processes() -> Result<Vec<CwdProc>, String> {
    match looked() {
        Some(all) => all.map(|v| v.into_iter().filter(|p| p.fd == "cwd").collect()),
        None => crate::platform::open_files(true),
    }
}

/// Every open file of every process, memory-mapped ones included; `cwd` is the file.
pub fn open_files() -> Result<Vec<CwdProc>, String> {
    looked().unwrap_or_else(|| crate::platform::open_files(false))
}

