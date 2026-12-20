//! The scratch folders coding agents keep under the system's temp folder. Claude Code
//! gives every session one, and nothing clears them until a reboot: tens of gigabytes on a
//! Mac that stays on.
//!
//! One item per session's folder. It is kept while its session is running (when the
//! folder's name is the session's id), while a process works inside it, and for
//! `recent_days` after the last change anywhere in it. A folder named by a number sparekit
//! can't tie to a session goes by the last change alone, and says so. What goes moves to
//! the Trash, so `restore` brings it back until the Trash is emptied.
//!
//! Source: the scratch folder each agent's holder declares under the system's temp folder,
//!   read two levels down; the holders' session records, to tie a folder to its session;
//!   and the system's list of open files, for a process working inside.
//! Source absent: no declared folder there gives nothing, and the scan names each one as
//!   not on this machine.
//! Source unreadable: a folder that can't be listed gives nothing, and the scan still says
//!   it was read. Session records that can't be read, or open files that can't be listed,
//!   keep every folder by an unknown holding.
//! Doesn't see: agents whose holder declares no scratch folder; folders other than
//!   `s/<number>` and `<project>/<session id>`; files lying loose in the temp folder.
//! Tested by: tests/tools.rs an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old

use crate::config::Config;
use crate::hosts::CwdProc;
use crate::model::{Fact, Resource};
use crate::util::id_for;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const KIND: &str = "agent-temp";
fn dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn looks_like_session_id(name: &str) -> bool {
    name.len() == 36 && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}


/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[
    ("cb_temp", "nothing makes it again; sparekit restore moves it back until the Trash is emptied"),
    ("temp_files", "what {agent} sessions put in their scratch folder: downloads, drafts, test output"),
    ("temp_no_session", "sparekit can't tell which {agent} session it belongs to, so it goes by the last change inside"),
    ("temp_session_ended", "its {agent} session isn't running"),
];

/// The scratch folders agents leave in the temp folder, one a session.
pub const PROVIDER: crate::provider::Provider = crate::provider::Provider {
    id: "agent-temp",
    kinds: &[
        // Found from: one per session folder in each agent's scratch folder, `s/<number>` or
        //   `<project>/<session id>`.
        // The owner's word: not on the list a policy may remove: one may hold the user's own
        //   draft, which nothing makes again (2026-12-20). A person may still remove one.
        // Tested by: tests/tools.rs an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old
        crate::provider::Kind { id: KIND, name: "agent scratch folder", action: crate::provider::Action::Trash, checks: &["proc_inside", "temp_session", "temp_recent"], loses: &["temp_files"], comes_back: &["cb_temp"], gone: &["gone_temp"] },
    ],
    words: WORDS,
    needs: &[],
    on: |cfg| cfg.ai && !cfg.agent_temp_dirs.is_empty(),
    discover: |look| {
        for (agent, dir) in &look.cfg.agent_temp_dirs {
            look.sources.push(crate::ai::dir_source("agent-temp", KIND, &format!("{agent} scratch folders"), dir));
        }
        discover(look.cfg, look.now)
    },
    find,
};

/// Every session folder under the configured temp folders: (item, folder to measure).
pub fn discover(cfg: &Config, now: u64) -> Vec<(Resource, Option<PathBuf>)> {
    if !cfg.agent_temp_dirs.iter().any(|(_, d)| d.is_dir()) {
        return vec![];
    }
    let mut all = Vec::new();
    let open = if cfg.check_processes { crate::hosts::open_files() } else { Ok(vec![]) };
    let hosts = crate::hosts::load(cfg);
    // A record of sessions that couldn't be read may name any of these folders.
    let ids = crate::records::session_ids(&hosts);
    let look = Look { open, running: ids.running, idle: ids.open, unread: ids.unread };
    for (agent, root) in &cfg.agent_temp_dirs {
        for top in dirs(root) {
            let top_name = top.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            for dir in dirs(&top) {
                let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // `s/<number>` and `<project>/<session id>`; anything else isn't a session's.
                let session = looks_like_session_id(&name).then(|| name.clone());
                if session.is_none() && top_name != "s" {
                    continue;
                }
                all.push((agent, dir, name, session));
            }
        }
    }
    crate::util::each(&all, |(agent, dir, name, session)| (judge(cfg, now, &look, agent, dir, name, session.as_deref()), Some(dir.clone())))
}

/// What is true of the machine now, read once for all the folders.
struct Look {
    open: Result<Vec<CwdProc>, String>,
    /// Ids of the sessions with a process.
    running: HashSet<String>,
    /// Ids of the desktop app's sessions that aren't archived.
    idle: HashSet<String>,
    unread: bool,
}

fn judge(cfg: &Config, now: u64, look: &Look, agent: &str, dir: &Path, name: &str, session: Option<&str>) -> Resource {
    let mut it = Resource {
        id: id_for(Path::new(&format!("{KIND}:{}", dir.display()))),
        kind: KIND.into(),
        name: format!("{agent} scratch folder {}", &name[..name.len().min(12)]),
        key: dir.to_string_lossy().into_owned(),
        path: Some(dir.to_path_buf()),
        comes_back: Fact::new("cb_temp", &[]),
        ..Default::default()
    };
    it.loses.push(Fact::new("temp_files", &[("agent", agent.to_string())]));
    match session {
        Some(id) if look.running.contains(id) => it.holdings.push(Fact::new("temp_session_open", &[("agent", agent.to_string())])),
        Some(id) if look.idle.contains(id) => it.holdings.push(Fact::new("temp_session_idle", &[("agent", agent.to_string())])),
        Some(_) => it.facts.push(Fact::new("temp_session_ended", &[("agent", agent.to_string())])),
        None => it.facts.push(Fact::new("temp_no_session", &[("agent", agent.to_string())])),
    }
    if look.unread {
        it.holdings.push(Fact::new("temp_sessions_unknown", &[("agent", agent.to_string())]));
    }
    match &look.open {
        Ok(list) => {
            if let Some(p) = crate::hosts::using(list, dir) {
                it.holdings.push(Fact::new("temp_in_use", &[("pid", p.pid.to_string()), ("command", p.command.clone())]));
            }
        }
        Err(_) => it.holdings.push(Fact::new("procs_unknown_repo", &[])),
    }
    it.last_used = crate::util::newest_under(dir);
    match it.last_used {
        Some(t) => {
            let d = now.saturating_sub(t) / 86_400;
            if d < cfg.recent_days as u64 {
                it.holdings.push(Fact::new("recent", &[("days", d.to_string()), ("limit", cfg.recent_days.to_string())]));
            }
        }
        None => it.holdings.push(Fact::new("temp_unknown", &[])),
    }
    it.looked_at(&["proc_inside", "temp_session", "temp_recent"]);
    it.fingerprint = format!("{:?}", it.last_used);
    crate::caches::trash(cfg, &mut it);
    it
}

/// The same folder judged again now, for `remove`.
pub fn find(cfg: &Config, old: &Resource) -> Option<Resource> {
    let mut it = discover(cfg, crate::util::now_secs()).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)?;
    it.removable = it.holdings.is_empty();
    Some(it)
}
