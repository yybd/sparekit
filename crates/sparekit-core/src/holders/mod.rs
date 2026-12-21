//! Holders: the programs that use resources, one file a holder. A holder file says how to
//! tell the program, where it makes things, and how to read its records. Every part is
//! optional: a program with no records still has a holder, so its processes are told.
//!
//! **A holder says what is, and never what may go.** Its records are read into states (a
//! session running, a conversation open in a folder, a worktree a session holds, a session
//! open in the app); what each state holds is decided once for every holder by the check on
//! programs' records (`hosts`), and a record that is there and can't be read is an unknown
//! holding on everything it could name. No code in this folder names a holding. Another
//! holder is another file here and a line in `ALL`; no text in any language names it.
//! How sparekit is talked to from a program (its MCP server) is not here: `interfaces`.
//!
//! `shown` names the holders of a folder found now, for the page: shown, never decided by.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod cursor;
mod others;
pub mod shown;
pub use shown::{agent, checkout, cli_agent, en, mixed_en, of, Owners};

use crate::config::Config;
use std::path::{Path, PathBuf};

pub struct Holder {
    /// In codes and in the report: `codex`.
    pub id: &'static str,
    /// As people know it: `Codex`.
    pub name: &'static str,
    /// The names of the programs it runs as.
    pub programs: &'static [&'static str],
    /// npm packages it is run from, when the process is `node`.
    pub packages: &'static [&'static str],
    /// The names its app has had, without `.app`.
    pub apps: &'static [&'static str],
    /// A process that is this agent and has none of the names above. Given the whole path
    /// of the program, or of the script `node` or `python` was given to run.
    pub is: Option<fn(&str) -> bool>,
    /// Where it makes things: providers use it to find them and say whose they are.
    pub makes: Makes,
    /// Each place it keeps records, and how each is read.
    pub records: &'static [Records],
    /// What a process under one of its sessions is to it, when its command line tells.
    pub child: Option<Tells>,
}

impl Holder {
    pub const NONE: Holder = Holder {
        id: "",
        name: "",
        programs: &[],
        packages: &[],
        apps: &[],
        is: None,
        makes: Makes::NONE,
        records: &[],
        child: None,
    };
}

/// Where a holder makes things.
pub struct Makes {
    /// The folder it makes worktrees in, under the home folder.
    pub worktrees: Option<&'static str>,
    /// The folder it makes worktrees in, inside the repo they are of: `.claude/worktrees`.
    pub repo_worktrees: Option<&'static str>,
    /// The folder its sessions make scratch folders in, one a session.
    pub scratch: Option<fn() -> PathBuf>,
    /// What it keeps on disk, for the list of agents' data: title, folder under home, kind.
    pub data: &'static [(&'static str, &'static str, &'static str)],
}

impl Makes {
    pub const NONE: Makes = Makes { worktrees: None, repo_worktrees: None, scratch: None, data: &[] };
}

/// One place a holder keeps records.
pub struct Records {
    /// What they are: `sessions` (running now), `leases` (worktrees its sessions hold),
    /// `chats` (its conversations) or `open` (its sessions open in its app).
    pub what: &'static str,
    /// Where they are by default, under the home folder (`{app}`: the system's folder of
    /// apps' data). Empty: the settings say, through `place`.
    pub home: &'static str,
    /// Where they are on this machine, from the settings. None: not looked for here.
    pub place: fn(&Config) -> Option<PathBuf>,
    pub read: fn(&Path) -> Read,
}

/// What reading one place of records came to. `Read::Read` is the word the model uses.
#[allow(clippy::enum_variant_names)]
pub enum Read {
    /// Nothing there, and the program doesn't run.
    Absent,
    /// Records there and not read. `how`: `closed` (couldn't open them), `broken` (couldn't
    /// make sense of them), `version` (a format sparekit doesn't read) or `elsewhere` (not
    /// found while the program runs). `version` names the one found; `read` is what could
    /// be read beside them, which is still true.
    Unreadable { place: Option<PathBuf>, how: &'static str, version: String, read: Vec<State> },
    /// Read at `place`: `total` records, `open` of them not archived, and the states found.
    Read { place: PathBuf, total: usize, open: usize, states: Vec<State> },
}

impl Read {
    pub fn unreadable(place: Option<PathBuf>, how: &'static str) -> Read {
        Read::Unreadable { place, how, version: String::new(), read: vec![] }
    }
}

/// One thing a holder's records say is so now. Each names what it is about: a path, or a
/// pid with its start time.
#[derive(Clone, Debug)]
pub enum State {
    /// A session running now.
    Session(Session),
    /// A conversation, not archived, open in a folder.
    Conversation(Talk),
    /// A worktree a session holds.
    Lease(Lease),
    /// The id of a session open in the app, running or not: it may be gone back to.
    Open(String),
}

/// A session running now, as its record says.
#[derive(Clone, Debug)]
pub struct Session {
    /// The holder whose session it is; the core fills it in.
    pub holder: &'static str,
    pub pid: i32,
    /// When it started, in unix seconds.
    pub started: Option<u64>,
    /// The folder it works in.
    pub cwd: PathBuf,
    pub name: Option<String>,
    pub session_id: Option<String>,
    /// What it says it is doing: `idle`, `busy`…
    pub status: Option<String>,
    /// Since when, in unix seconds.
    pub status_since: Option<u64>,
    /// Its conversation is on disk, where it is read from to go on with it.
    pub saved: bool,
    /// The holder whose app would open it again when written to, if one would.
    pub reopened_by: Option<&'static str>,
}

/// A worktree a session holds: the session's id, and what its own record says.
#[derive(Clone, Debug)]
pub struct Lease {
    /// The holder whose session holds it; the core fills it in.
    pub holder: &'static str,
    pub path: PathBuf,
    pub session_id: String,
    pub session: Option<SessionInfo>,
    /// The session's file is there and couldn't be read: it may be open.
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub title: Option<String>,
    pub archived: bool,
    pub last_activity_ms: Option<u64>,
}

/// How a holder tells a process under one of its sessions, from its arguments.
pub type Tells = fn(&[String]) -> Option<Child>;

/// What a process under a session is to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Child {
    /// What the session runs for itself.
    Own,
    /// Something it was asked to run.
    Asked,
}

/// Every agent sparekit knows. The order is the order they are shown in.
pub const ALL: &[&Holder] = &[
    &claude::CODE,
    &claude::DESKTOP,
    &codex::AGENT,
    &antigravity::AGENT,
    &cursor::AGENT,
    &others::GEMINI,
    &others::AIDER,
    &others::OPENCODE,
    &others::AMP,
    &others::COPILOT,
];

/// A holder left out, by its id: only a test sets it, to see what taking that holder out
/// of the code would offer.
static LEFT_OUT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Leave the holder `id` out of everything that follows, or none.
pub fn leave_out(id: Option<&str>) {
    *LEFT_OUT.lock().unwrap() = id.map(String::from);
}

/// Every holder, as `ALL`, but for one a test left out.
pub fn every() -> impl Iterator<Item = &'static Holder> {
    let out = LEFT_OUT.lock().unwrap().clone();
    ALL.iter().copied().filter(move |a| out.as_deref() != Some(a.id))
}

/// The holder of this id.
pub fn by_id(id: &str) -> Option<&'static Holder> {
    every().find(|a| a.id == id)
}

/// The name people know an agent by, from its id. An id nobody knows is shown as it is.
pub fn name(id: &str) -> &str {
    every().find(|a| a.id == id).map_or(id, |a| a.name)
}

/// The agent a program is, by its name or its whole path.
pub fn of_program(path: &str) -> Option<&'static Holder> {
    let base = crate::util::program_name(path);
    let path = path.replace('\\', "/");
    every().find(|a| a.programs.contains(&base) || a.is.is_some_and(|f| f(&path)))
}

/// The agent a script is, when the process itself is `node` or `python`.
pub fn of_script(script: &str) -> Option<&'static Holder> {
    let script = &script.replace('\\', "/");
    of_program(script).or_else(|| every().find(|a| a.packages.iter().any(|p| script.contains(&format!("/node_modules/{p}/")))))
}

/// The agent an app is, by the name of its bundle.
pub fn of_app(app: &str) -> Option<&'static Holder> {
    every().find(|a| a.apps.contains(&app))
}

/// One conversation that isn't archived, and a folder it works in.
#[derive(Clone, Debug)]
pub struct Talk {
    pub cwd: PathBuf,
    pub title: String,
    /// When it last went on, in unix seconds. None when that can't be read.
    pub at: Option<u64>,
}

/// A conversation that isn't archived, with the agent it belongs to.
#[derive(Clone, Debug)]
pub struct Thread {
    /// The agent's id.
    pub agent: &'static str,
    pub cwd: PathBuf,
    pub title: String,
    pub updated_secs: Option<u64>,
}

/// Where each agent keeps its conversations on this machine.
pub fn chat_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    every()
        .flat_map(|a| a.records.iter().filter(|r| r.what == "chats" && !r.home.is_empty()).map(move |r| (a.id.to_string(), crate::platform::place(home, r.home))))
        .collect()
}

/// A holder's place of conversations, from the settings.
pub(crate) fn chat_place(cfg: &Config, id: &str) -> Option<PathBuf> {
    cfg.chat_dirs.iter().find(|(a, _)| a == id).map(|(_, d)| d.clone())
}

/// Where each agent makes worktrees on this machine.
pub fn worktree_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    every().filter_map(|a| Some((a.id.to_string(), home.join(a.makes.worktrees?)))).collect()
}

/// The holder that makes worktrees inside a repo where `path` is: Claude Code's
/// `.claude/worktrees`.
pub fn repo_worktree_maker(path: &Path) -> Option<&'static Holder> {
    every().find(|a| a.makes.repo_worktrees.is_some_and(|w| crate::util::passes(path, &w.split('/').collect::<Vec<_>>())))
}

/// Where each holder's sessions make scratch folders on this machine.
pub fn scratch_dirs() -> Vec<(String, PathBuf)> {
    every().filter_map(|a| Some((a.name.to_string(), (a.makes.scratch?)()))).collect()
}

/// What the agents keep on disk: title, folder, kind.
pub fn data(home: &Path) -> Vec<(String, PathBuf, String)> {
    every().flat_map(|a| a.makes.data.iter()).map(|(t, p, w)| (t.to_string(), crate::platform::place(home, p), w.to_string())).collect()
}

/// True when there is nothing at this path, as far as can be told: one that can't even be
/// looked at is there.
pub(crate) fn missing(p: &Path) -> bool {
    matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The folder a `file://` address names.
pub(crate) fn file_uri(s: &str) -> Option<PathBuf> {
    let b = s.strip_prefix("file://")?.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    (out.first() == Some(&b'/')).then(|| crate::platform::path_of(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_an_id_of_its_own_and_a_name() {
        let mut ids: Vec<_> = ALL.iter().map(|a| a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len());
        assert!(ALL.iter().all(|a| !a.id.is_empty() && !a.name.is_empty() && a.id.chars().all(|c| c.is_ascii_lowercase() || c == '-')));
    }

    /// No two agents claim the same program, package or app: the first would win in silence.
    #[test]
    fn no_two_agents_claim_the_same_name() {
        for pick in [|a: &Holder| a.programs, |a: &Holder| a.packages, |a: &Holder| a.apps] {
            let mut all: Vec<_> = ALL.iter().flat_map(|a| pick(a).iter()).collect();
            let n = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), n, "{all:?}");
        }
    }

    /// What holds for every place of records, whatever its format: with nothing on the
    /// machine there are no records, and a file in their place that isn't one is records that
    /// couldn't be read. Neither is ever an empty list that was read.
    #[test]
    fn records_not_there_are_absent_and_broken_ones_are_unreadable() {
        for a in ALL {
            for r in a.records {
                let t = tempfile::tempdir().unwrap();
                let at = format!("{}/{}", a.id, r.what);
                // Absent, or elsewhere when the program runs on this machine now.
                let none = (r.read)(&t.path().join("none"));
                assert!(matches!(none, Read::Absent | Read::Unreadable { how: "elsewhere", .. }), "{at}");
                assert!(!matches!((r.read)(t.path()), Read::Unreadable { .. }), "{at}: an empty folder");
                // Every file the reader would look for, with rubbish in it.
                for f in broken_files(a.id, r.what) {
                    let p = t.path().join(f);
                    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                    std::fs::write(&p, "this is no database").unwrap();
                }
                assert!(matches!((r.read)(t.path()), Read::Unreadable { how: "broken", .. }), "{at}: broken records");
                // The core makes the holding, with the holder's name, and no worktree is offered.
                let mut cfg = crate::config::Config::isolated(t.path().join("state"));
                (cfg.claude_sessions_dir, cfg.claude_desktop_dir) = (Some(t.path().into()), Some(t.path().into()));
                cfg.chat_dirs = vec![(a.id.to_string(), t.path().to_path_buf())];
                let h = crate::hosts::load(&cfg);
                if r.what == "open" {
                    assert!(h.open_unread, "{at}");
                } else {
                    let f = h.unread.iter().find(|f| f.args.get("agent").map(String::as_str) == Some(a.name)).unwrap_or_else(|| panic!("{at}: {:?}", h.unread));
                    assert_eq!(f.args["how"], "broken");
                }
            }
        }
    }

    /// An agent with a reader names here the file a broken list is: a new agent has to say.
    fn broken_files(id: &str, what: &str) -> &'static [&'static str] {
        match (id, what) {
            ("codex", _) => &["state_5.sqlite"],
            ("antigravity", _) => &["antigravity/conversation_summaries.db"],
            ("cursor", _) => &["User/globalStorage/state.vscdb"],
            // A name that is no pid: broken whatever runs (pid 1 is init on Unix, nothing on Windows).
            ("claude", "sessions") => &["broken.json"],
            ("claude-desktop", "leases") => &["git-worktrees.json"],
            ("claude-desktop", "open") => &["claude-code-sessions/a/b/local_x.json"],
            other => panic!("{other:?} reads records: name the file it reads in `broken_files`"),
        }
    }
}
