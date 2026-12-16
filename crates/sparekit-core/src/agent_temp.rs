//! The scratch folders coding agents keep under the system's temp folder. Claude Code
//! gives every session one, and nothing clears them until a reboot: tens of gigabytes on a
//! Mac that stays on.
//!
//! One item per session's folder. It is kept while its session is running (when the
//! folder's name is the session's id), while a process works inside it, and for
//! `recent_days` after the last change anywhere in it. A folder named by a number sparekit
//! can't tie to a session goes by the last change alone, and says so. What goes moves to
//! the Trash, so `restore` brings it back until the Trash is emptied.

use crate::config::Config;
use crate::hosts::CwdProc;
use crate::model::{Fact, Item};
use crate::util::id_for;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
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

/// The newest change of anything under `p`, the folders themselves included. None when
/// something couldn't be read: then nothing is known. Links aren't followed.
fn newest(p: &Path) -> Option<u64> {
    let mut newest = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let m = fs::symlink_metadata(&d).ok()?;
        newest = newest.max(u64::try_from(m.mtime()).unwrap_or(0));
        if !m.is_dir() {
            continue;
        }
        for e in fs::read_dir(&d).ok()? {
            let e = e.ok()?;
            if e.file_type().ok()?.is_dir() {
                stack.push(e.path());
            } else {
                let m = fs::symlink_metadata(e.path()).ok()?;
                newest = newest.max(u64::try_from(m.mtime()).unwrap_or(0));
            }
        }
    }
    Some(newest)
}

/// Every session folder under the configured temp folders: (item, folder to measure).
pub fn discover(cfg: &Config, now: u64, cwd: &Result<Vec<CwdProc>, String>, running: &HashSet<String>) -> Vec<(Item, Option<PathBuf>)> {
    let mut out = Vec::new();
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
                out.push((judge(cfg, now, cwd, running, agent, &dir, &name, session.as_deref()), Some(dir)));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn judge(cfg: &Config, now: u64, cwd: &Result<Vec<CwdProc>, String>, running: &HashSet<String>, agent: &str, dir: &Path, name: &str, session: Option<&str>) -> Item {
    let mut it = Item {
        id: id_for(Path::new(&format!("{KIND}:{}", dir.display()))),
        kind: KIND.into(),
        name: format!("{agent} scratch folder {}", &name[..name.len().min(12)]),
        key: dir.to_string_lossy().into_owned(),
        path: Some(dir.to_path_buf()),
        method: "trash".into(),
        comes_back: Fact::new("cb_temp", &[]),
        ..Default::default()
    };
    it.loses.push(Fact::new("temp_files", &[("agent", agent.to_string())]));
    it.facts.push(Fact::new("trash_note", &[]));
    match session {
        Some(id) if running.contains(id) => it.blockers.push(Fact::new("temp_session_open", &[("agent", agent.to_string())])),
        Some(_) => it.facts.push(Fact::new("temp_session_ended", &[("agent", agent.to_string())])),
        None => it.facts.push(Fact::new("temp_no_session", &[("agent", agent.to_string())])),
    }
    match cwd {
        Ok(list) => {
            let me = std::process::id() as i32;
            let real = crate::util::canon(dir);
            if let Some(p) = list.iter().find(|p| p.pid != me && (p.cwd.starts_with(dir) || p.cwd.starts_with(&real))) {
                it.blockers.push(Fact::new("temp_in_use", &[("pid", p.pid.to_string()), ("command", p.command.clone())]));
            }
        }
        Err(_) => it.blockers.push(Fact::new("procs_unknown_repo", &[])),
    }
    it.last_used = newest(dir);
    match it.last_used {
        Some(t) => {
            let d = now.saturating_sub(t) / 86_400;
            if d < cfg.recent_days as u64 {
                it.blockers.push(Fact::new("recent", &[("days", d.to_string()), ("limit", cfg.recent_days.to_string())]));
            }
        }
        None => it.blockers.push(Fact::new("temp_unknown", &[])),
    }
    it.fingerprint = format!("{:?}", it.last_used);
    if !cfg.trash_dir.as_ref().is_some_and(|d| d.is_dir()) {
        it.blockers.push(Fact::new("no_trash", &[]));
    }
    it
}

/// The same folder judged again now, for `remove`.
pub fn find(cfg: &Config, old: &Item) -> Option<Item> {
    let cwd = if cfg.check_processes { crate::hosts::cwd_processes() } else { Ok(vec![]) };
    let running: HashSet<String> = crate::hosts::load(cfg).claude_procs.into_iter().filter_map(|p| p.session_id).collect();
    let mut it = discover(cfg, crate::util::now_secs(), &cwd, &running).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)?;
    it.removable = it.blockers.is_empty();
    Some(it)
}
