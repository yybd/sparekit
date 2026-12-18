//! What sparekit knows of each coding agent, one file an agent. Every part is optional: the
//! programs it runs as, the folder it makes worktrees in, its list of conversations, and how
//! sparekit's MCP server is connected to it.
//!
//! **An agent's file says what it found. It never decides.** A conversation that is open
//! holds the folder it works in, and a list that is there and can't be read keeps every
//! worktree: both rules are the engine's (`classify`), the same for every agent. Another
//! agent is another file here and a line in `ALL`; no text in any language names it.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod link;
mod others;

use crate::model::{ChatRecord, Fact};
use std::path::{Path, PathBuf};

/// Reads an agent's list of conversations from its data folder.
pub type Reader = fn(&Path) -> Chats;

pub struct Agent {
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
    /// Where it makes worktrees, under the home folder.
    pub worktrees: Option<&'static str>,
    /// Its data folder under the home folder, and how its list of conversations is read.
    pub chats: Option<(&'static str, Reader)>,
    /// What it keeps on disk, for the list of agents' data: title, folder under home, kind.
    pub data: &'static [(&'static str, &'static str, &'static str)],
    /// How sparekit's MCP server is connected to it. None when it isn't on this machine.
    pub link: Option<fn(&Path, &str) -> Option<link::AgentLink>>,
}

impl Agent {
    pub const NONE: Agent =
        Agent { id: "", name: "", programs: &[], packages: &[], apps: &[], is: None, worktrees: None, chats: None, data: &[], link: None };
}

/// Every agent sparekit knows. The order is the order they are shown in.
pub const ALL: &[&Agent] = &[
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

/// The name people know an agent by, from its id. An id nobody knows is shown as it is.
pub fn name(id: &str) -> &str {
    ALL.iter().find(|a| a.id == id).map_or(id, |a| a.name)
}

/// The agent a program is, by its name or its whole path.
pub fn of_program(path: &str) -> Option<&'static Agent> {
    let base = path.rsplit('/').next().unwrap_or(path);
    ALL.iter().copied().find(|a| a.programs.contains(&base) || a.is.is_some_and(|f| f(path)))
}

/// The agent a script is, when the process itself is `node` or `python`.
pub fn of_script(script: &str) -> Option<&'static Agent> {
    of_program(script).or_else(|| ALL.iter().copied().find(|a| a.packages.iter().any(|p| script.contains(&format!("/node_modules/{p}/")))))
}

/// The agent an app is, by the name of its bundle.
pub fn of_app(app: &str) -> Option<&'static Agent> {
    ALL.iter().copied().find(|a| a.apps.contains(&app))
}

/// One conversation that isn't archived, and a folder it works in.
#[derive(Clone, Debug)]
pub struct Talk {
    pub cwd: PathBuf,
    pub title: String,
    /// When it last went on, in unix seconds. None when that can't be read.
    pub at: Option<u64>,
}

/// What reading an agent's list of conversations came to.
pub enum Chats {
    /// It keeps no list on this machine.
    Absent,
    /// A list is there and wasn't read. `how`: `closed` (couldn't open it), `broken`
    /// (couldn't make sense of it) or `version` (a format sparekit doesn't read).
    Unreadable { path: Option<PathBuf>, how: &'static str },
    /// `total` conversations, `open` of them not archived, and where those work.
    Read { path: PathBuf, total: usize, open: usize, talks: Vec<Talk> },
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

/// Every agent's list, read. `dirs` says where each one's data is: an agent with no folder
/// there is `off`, which a test's machine is and a real one never.
#[derive(Default)]
pub struct Lists {
    pub records: Vec<ChatRecord>,
    pub threads: Vec<Thread>,
    pub notes: Vec<String>,
    pub sources: Vec<String>,
    /// One for each list that is there and wasn't read. While any is here, no worktree is offered.
    pub unread: Vec<Fact>,
}

pub fn lists(dirs: &[(String, PathBuf)]) -> Lists {
    let mut out = Lists::default();
    for a in ALL {
        let Some((_, read)) = a.chats else { continue };
        let mut r = ChatRecord { agent: a.id.into(), name: a.name.into(), state: "off".into(), ..Default::default() };
        if let Some((_, dir)) = dirs.iter().find(|(id, _)| id == a.id) {
            match read(dir) {
                Chats::Absent => r.state = "absent".into(),
                Chats::Unreadable { path, how } => {
                    r.state = "unreadable".into();
                    let at = path.as_deref().map(|p| format!(" ({})", crate::util::tilde(p))).unwrap_or_default();
                    let what = match how {
                        "version" => format!("{} keeps its conversations{at} in a format sparekit doesn't read", a.name),
                        "closed" => format!("Couldn't open {}'s data{at}", a.name),
                        _ => format!("Couldn't read {}'s conversation list{at}", a.name),
                    };
                    out.notes.push(format!(
                        "{what}, so sparekit can't tell which worktrees its open conversations use: none is offered for removal."
                    ));
                    out.unread.push(Fact::new("unread_chat", &[("agent", a.name.to_string()), ("how", how.to_string())]));
                    r.path = path;
                }
                Chats::Read { path, total, open, talks } => {
                    r.state = "read".into();
                    (r.threads, r.open) = (total, open);
                    out.sources.push(format!(
                        "{}'s conversation list ({}): {total} conversation(s), {open} not archived",
                        a.name,
                        crate::util::tilde(&path)
                    ));
                    r.path = Some(path);
                    out.threads.extend(talks.into_iter().map(|t| Thread {
                        agent: a.id,
                        cwd: t.cwd,
                        title: t.title.chars().take(80).collect(),
                        updated_secs: t.at,
                    }));
                }
            }
        }
        out.records.push(r);
    }
    out
}

/// Where each agent's data is on this machine, for `lists`.
pub fn chat_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    ALL.iter().filter_map(|a| Some((a.id.to_string(), home.join(a.chats?.0)))).collect()
}

/// Where each agent makes worktrees on this machine.
pub fn worktree_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    ALL.iter().filter_map(|a| Some((a.id.to_string(), home.join(a.worktrees?)))).collect()
}

/// What the agents keep on disk: title, folder, kind.
pub fn data(home: &Path) -> Vec<(String, PathBuf, String)> {
    ALL.iter().flat_map(|a| a.data.iter()).map(|(t, p, w)| (t.to_string(), home.join(p), w.to_string())).collect()
}

/// True when there is nothing at this path, as far as can be told: one that can't even be
/// looked at is there.
pub(crate) fn missing(p: &Path) -> bool {
    matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The folder a `file://` address names.
pub(crate) fn file_uri(s: &str) -> Option<PathBuf> {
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
        for pick in [|a: &Agent| a.programs, |a: &Agent| a.packages, |a: &Agent| a.apps] {
            let mut all: Vec<_> = ALL.iter().flat_map(|a| pick(a).iter()).collect();
            let n = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), n, "{all:?}");
        }
    }

    /// What holds for every agent that keeps a list, whatever its format: with nothing on the
    /// machine there is no list, and a file in the list's place that isn't one is a list that
    /// couldn't be read. Neither is ever an empty list that was read.
    #[test]
    fn a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable() {
        for a in ALL {
            let Some((_, read)) = a.chats else { continue };
            let t = tempfile::tempdir().unwrap();
            assert!(matches!(read(&t.path().join("none")), Chats::Absent), "{}", a.id);
            assert!(matches!(read(t.path()), Chats::Absent), "{}: an empty folder", a.id);
            // Every file the agent's reader would look for, with rubbish in it.
            for f in broken_files(a.id) {
                let p = t.path().join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, "this is no database").unwrap();
            }
            assert!(matches!(read(t.path()), Chats::Unreadable { .. }), "{}: a broken list", a.id);
            let l = lists(&[(a.id.to_string(), t.path().to_path_buf())]);
            assert_eq!(l.unread.len(), 1, "{}", a.id);
            assert_eq!(l.unread[0].args.get("agent").map(String::as_str), Some(a.name));
            assert!(l.threads.is_empty());
        }
    }

    /// An agent with a reader names here the file a broken list is: a new agent has to say.
    fn broken_files(id: &str) -> &'static [&'static str] {
        match id {
            "codex" => &["state_5.sqlite"],
            "antigravity" => &["antigravity/conversation_summaries.db"],
            "cursor" => &["User/globalStorage/state.vscdb"],
            other => panic!("{other} reads a list of conversations: name the file it reads in `broken_files`"),
        }
    }
}
