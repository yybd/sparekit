//! The check on programs' records: what every holder's states hold, decided here once for
//! every holder. A holder only reads its records into states (`holders`); `hosts` gathers
//! them. This is the one place that says what they hold:
//!
//! - **a folder**: a session working in it, a worktree a session holds, a conversation open
//!   in it; and records there and not read, which may name it;
//! - **a session**: what its record says of it, whether it is quiet, and whether it can be
//!   gone back to after a stop;
//! - **a scratch folder**: whether the session that made it is running or open in an app.
//!
//! Every word these holdings are said in takes the holder's name, so a new holder adds no
//! words (`a_new_holder_adds_no_words`).

use crate::hosts::{HostData, Session};
use crate::model::{Fact, Hold};
use std::collections::HashSet;
use std::path::Path;

/// What the records say of a folder: every session that holds it, and whether any record
/// names it at all.
#[derive(Default)]
pub struct OnPath {
    /// Every open session or conversation that names it.
    pub holds: Vec<Hold>,
    /// Some record named it: the recency rule doesn't stand in for them.
    pub covered: bool,
    /// Whose it is, by the record that named it first.
    pub source: Option<String>,
    /// The state of a lease on it: open, archived, unread or missing.
    pub lease: Option<String>,
    pub notes: Vec<String>,
    /// What wasn't looked at: a lease whose session couldn't be read, and records there and
    /// not read, which may name it.
    pub unknown: Vec<Fact>,
}

fn days_ago(secs: u64) -> u64 {
    crate::util::now_secs().saturating_sub(secs) / 86_400
}

/// What every holder's records say of the folder at `p` (canonical).
pub fn on_path(h: &HostData, p: &Path) -> OnPath {
    let mut out = OnPath::default();
    if let Some(lease) = h.leases.get(p) {
        let who = crate::holders::name(lease.holder);
        out.source = Some(lease.holder.into());
        match &lease.session {
            Some(s) if !s.archived => {
                out.covered = true;
                out.lease = Some("open".into());
                let title = s.title.clone().unwrap_or_else(|| lease.session_id.clone());
                let days = s.last_activity_ms.map(|ms| days_ago(ms / 1000));
                let ago = days.map(|d| format!(", last active {d} day(s) ago")).unwrap_or_default();
                out.holds.push(Hold {
                    by: lease.holder.into(),
                    detail: format!("leased by the open {who} session \"{title}\"{ago}"),
                    session: Some(title),
                    days,
                    lease: true,
                });
            }
            // An archived session ends its own hold and nothing else: work in the folder
            // since then still counts, by the recency rule.
            Some(_) => {
                out.lease = Some("archived".into());
                out.notes.push(format!("Its {who} session is archived."));
            }
            None if lease.unread => {
                out.covered = true;
                out.lease = Some("unread".into());
                out.unknown.push(Fact::new("wt_session_unread", &[("agent", who.to_string())]));
            }
            None => {
                out.lease = Some("missing".into());
                out.notes.push(format!("{who} lists a lease by session {}, which sparekit can't find.", lease.session_id));
            }
        }
    }
    for th in h.threads.iter().filter(|t| crate::util::inside(&t.cwd, p)) {
        out.covered = true;
        if out.source.is_none() {
            out.source = Some(th.agent.into());
        }
        let days = th.updated_secs.map(days_ago);
        let ago = days.map(|d| format!(", last active {d} day(s) ago")).unwrap_or_default();
        let title = if th.title.is_empty() { "untitled".to_string() } else { th.title.clone() };
        out.holds.push(Hold {
            by: th.agent.into(),
            detail: format!("the open {} conversation \"{title}\" works in it{ago}", crate::holders::name(th.agent)),
            session: Some(title),
            days,
            lease: false,
        });
    }
    // A record of sessions that is there and couldn't be read may name this folder.
    out.unknown.extend(h.unread.iter().cloned());
    out
}

/// The sessions running in the folder at `p`, by their records.
pub fn sessions_in<'a>(h: &'a HostData, p: &'a Path) -> impl Iterator<Item = &'a Session> {
    h.sessions.iter().filter(move |c| crate::util::inside(&c.cwd, p))
}

/// The record of the session running as `pid`, if one says it is.
pub fn session_of(h: &HostData, pid: i32) -> Option<&Session> {
    h.sessions.iter().find(|c| c.pid == pid)
}

/// How many sessions their records say run now.
pub fn running(h: &HostData) -> usize {
    h.sessions.len()
}

/// What it takes for a session to go on after a stop.
#[derive(Clone, Copy)]
pub struct Back {
    /// Its conversation is on disk.
    pub saved: bool,
    /// An app has it as an open session, and starts it again when it is written to.
    pub in_app: bool,
}

/// What a session's record says of it.
pub enum OnSession {
    /// No record that tells: nothing more is asked, and this keeps it.
    Unknown(Fact),
    /// Its record says it is working: this keeps it.
    Busy(Fact),
    /// Quiet for this long; `now` keep it before anything else is asked, `after` once it is.
    Quiet { secs: u64, now: Vec<Fact>, after: Vec<Fact> },
}

/// A record's start time and its process's may differ by this much and still be one.
const RECORD_SLACK: u64 = 180;

/// What the record of the session `agent` runs as `exe`, started `started` seconds ago,
/// says. Only what its own record says counts as quiet: an agent that keeps no such record
/// is shown and no more.
pub fn on_session(agent: &str, exe_agent: Option<&str>, record: Option<&Session>, started: u64, back: Back, now: u64, limit_hours: u64) -> OnSession {
    let unknown = || OnSession::Unknown(Fact::new("session_no_record", &[("agent", agent.into())]));
    // The record's pid may have gone to another program since.
    let same = |c: &&Session| exe_agent == Some(agent) && c.started.is_some_and(|s| s.abs_diff(started) <= RECORD_SLACK);
    let Some((c, status, since)) = record.filter(same).and_then(|c| Some((c, c.status.as_deref()?, c.status_since?))) else {
        return unknown();
    };
    if status != "idle" {
        return OnSession::Busy(Fact::new("session_busy", &[]));
    }
    let quiet = now.saturating_sub(since);
    let mut first = Vec::new();
    if quiet < limit_hours.saturating_mul(3600) {
        first.push(Fact::new("session_recent", &[("hours", (quiet / 3600).to_string()), ("limit", limit_hours.to_string())]));
    }
    let mut after = Vec::new();
    if !back.in_app || c.reopened_by.is_none() {
        after.push(Fact::new("session_elsewhere", &[]));
    }
    if !back.saved {
        after.push(Fact::new("session_unsaved", &[]));
    }
    OnSession::Quiet { secs: quiet, now: first, after }
}

/// What the records say of sessions by their ids, for scratch folders.
pub struct SessionIds {
    /// Ids of the sessions with a process.
    pub running: HashSet<String>,
    /// Ids of sessions open in an app, running or not.
    pub open: HashSet<String>,
    /// A list of running or open sessions is there and couldn't be read: any may be either.
    pub unread: bool,
}

pub fn session_ids(h: &HostData) -> SessionIds {
    SessionIds {
        running: h.sessions.iter().filter_map(|p| p.session_id.clone()).collect(),
        open: if h.open_unread { HashSet::new() } else { h.open.clone() },
        unread: h.open_unread || h.unread.iter().any(|f| f.code == "unread_sessions"),
    }
}

/// The open sessions a stop may go back to, by their ids: none while their list can't be read.
pub fn open_ids(h: &HostData) -> HashSet<String> {
    if h.open_unread { HashSet::new() } else { h.open.clone() }
}
