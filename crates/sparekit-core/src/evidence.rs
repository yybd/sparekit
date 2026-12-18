//! The evidence set: for each worktree, every question that has to be answered before it
//! may go, with where the answer came from, whether that source was read, and what it found.
//!
//! **A worktree may go only when every question was read and found nothing.** The questions
//! are fixed here, not by whoever found the facts: a source that is missing, unread or not
//! looked at shows as such, and keeps the worktree. Every reason a worktree stays belongs to
//! one question, and one that belongs to none is a question of its own (`other`) that keeps
//! it: a new reason can't slip past the set by not being listed.
//!
//! The set is built from what the engine already concluded, plus every session that holds
//! the worktree (`held` names only the one that worked last).

use crate::classify::Ctx;
use crate::model::{Check, Fact, Hold, Worktree};

/// Every question asked of a worktree, in the order they are shown. `chat` is asked once for
/// each agent whose list of conversations sparekit reads.
pub const QUESTIONS: &[&str] = &["changes", "processes", "sessions", "desktop", "chat", "claims", "keep", "recent", "git", "files"];

/// The question a reason answers, and the agent it is about, if it is one agent's.
pub fn question(f: &Fact) -> (&'static str, String) {
    let c = f.code.as_str();
    let agent = || f.args.get("agent").cloned().unwrap_or_default();
    let q = match c {
        _ if c.starts_with("tree_dirty") => "changes",
        _ if c.starts_with("tree_proc") => "processes",
        "unread_sessions" => "sessions",
        "unread_desktop" | "wt_session_unread" => "desktop",
        _ if c.starts_with("tree_held_desktop") || c == "tree_quiet_desktop" => "desktop",
        _ if c.starts_with("tree_held_chat") || c == "tree_quiet_chat" || c == "unread_chat" => return ("chat", agent()),
        "tree_held_recent" => "recent",
        "claimed" | "unread_claim" => "claims",
        "kept_by_you" => "keep",
        "tree_locked" | "tree_locked_reason" | "tree_detached" | "tree_no_head" => "git",
        "tree_ignored" | "tree_release" | "tree_release_unknown" | "wt_ignored_unlisted" | "wt_build_unreadable" | "wt_nested_repo" => "files",
        _ => "other",
    };
    (q, String::new())
}

/// What `hold` says as a reason: the same words the worktree's own reason uses.
pub fn hold_fact(h: &Hold, quiet_days: u64) -> Fact {
    let who = if h.by == "claude-desktop" { "desktop" } else { "chat" };
    let s = ("s", h.session.clone().unwrap_or_default());
    let agent = ("agent", crate::agents::name(&h.by).to_string());
    match h.days {
        Some(d) if d >= quiet_days => Fact::new(&format!("tree_quiet_{who}"), &[s, agent, ("d", d.to_string())]),
        Some(d) => Fact::new(&format!("tree_held_{who}"), &[s, agent, ("d", d.to_string())]),
        None => Fact::new(&format!("tree_held_{who}_nodays"), &[s, agent]),
    }
}

/// The set for `w`, as it stands once every reason is in. `holds` are all the sessions that
/// name it. `looked_at_files`: whether what removing it would delete was read, which happens
/// only when nothing else keeps it.
pub fn of(ctx: &Ctx, w: &Worktree, holds: &[Hold], quiet_days: u64, looked_at_files: bool) -> Vec<Check> {
    let cfg = ctx.cfg;
    let h = &ctx.hosts;
    let has = |code: &str| w.blockers.iter().any(|b| b.code == code);
    let check = |q: &str, who: &str, state: &str| Check { q: q.into(), who: who.into(), state: state.into(), found: vec![] };
    let mut out = vec![
        check("changes", "", if w.dirty.is_none() { "unread" } else { "read" }),
        check("processes", "", if !cfg.check_processes { "off" } else if w.in_use_unknown { "unread" } else { "read" }),
        check(
            "sessions",
            "",
            if cfg.claude_sessions_dir.is_none() {
                "off"
            } else if h.unread.iter().any(|f| f.code == "unread_sessions") {
                "unread"
            } else {
                "read"
            },
        ),
        check(
            "desktop",
            "",
            match h.desktop.state.as_str() {
                _ if has("wt_session_unread") => "unread",
                "read" => "read",
                "absent" => "absent",
                "off" | "" => "off",
                _ => "unread",
            },
        ),
    ];
    for c in &h.chats {
        let state = match c.state.as_str() {
            "read" => "read",
            "absent" => "absent",
            "off" | "" => "off",
            _ => "unread",
        };
        out.push(check("chat", &c.name, state));
    }
    out.push(check("claims", "", if ctx.claims.unread.is_empty() { "read" } else { "unread" }));
    out.push(check("keep", "", "read"));
    out.push(check("recent", "", if cfg.recent_days == 0 { "off" } else { "read" }));
    out.push(check("git", "", "read"));
    let files_unread = ["wt_ignored_unlisted", "wt_build_unreadable", "tree_release_unknown"].iter().any(|c| has(c));
    out.push(check("files", "", if files_unread { "unread" } else if looked_at_files { "read" } else { "skipped" }));

    let put = |f: Fact, out: &mut Vec<Check>| {
        let (q, who) = question(&f);
        match out.iter_mut().find(|c| c.q == q && (q != "chat" || c.who == who)) {
            // One conversation in two folders of the worktree is still one conversation.
            Some(c) if c.found.contains(&f) => {}
            Some(c) => c.found.push(f),
            None => out.push(Check { q: q.into(), who, state: "read".into(), found: vec![f] }),
        }
    };
    // Every session that holds it, not only the one `held` names.
    for hold in holds {
        put(hold_fact(hold, quiet_days), &mut out);
    }
    for b in &w.blockers {
        // The holds are in already, all of them.
        let held = b.code.starts_with("tree_held_") || b.code.starts_with("tree_quiet_");
        if !held || b.code == "tree_held_recent" {
            put(b.clone(), &mut out);
        }
    }
    debug_assert!(out.iter().all(|c| QUESTIONS.contains(&c.q.as_str()) || c.q == "other"));
    out
}

/// One question and its answer, in English.
pub fn en(c: &Check) -> String {
    let q = match c.q.as_str() {
        "changes" => "uncommitted changes".to_string(),
        "processes" => "programs working in it".into(),
        "sessions" => "running Claude Code sessions".into(),
        "desktop" => "Claude desktop app sessions".into(),
        "chat" => format!("open {} conversations", c.who),
        "claims" => "claims from other tools".into(),
        "keep" => "your \"always keep\" list".into(),
        "recent" => "recent work in it".into(),
        "git" => "commits on no branch, or a lock".into(),
        "files" => "files removing it would lose".into(),
        other => other.into(),
    };
    let a = if !c.found.is_empty() {
        c.found.iter().map(crate::items::fact_en).collect::<Vec<_>>().join("; ")
    } else {
        match c.state.as_str() {
            "read" => "nothing".into(),
            "absent" => "not on this machine".into(),
            "off" => "not checked on this machine".into(),
            "skipped" => "not checked: something else already keeps it".into(),
            _ => "couldn't read".into(),
        }
    };
    format!("{q}: {a}")
}

/// Whether the set lets the worktree go: every question read, and nothing found.
pub fn allows(set: &[Check]) -> bool {
    !set.is_empty() && set.iter().all(Check::clear)
}

/// A worktree whose set doesn't allow it stays, whatever else was concluded: the question
/// that wasn't answered is the reason.
pub fn apply(w: &mut Worktree) {
    if w.removable && !allows(&w.evidence) {
        for c in w.evidence.iter().filter(|c| !c.clear()) {
            let q = if c.who.is_empty() { c.q.clone() } else { format!("{} ({})", c.q, c.who) };
            w.blockers.push(Fact::new("evidence_unread", &[("q", q)]));
        }
        w.removable = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_a_worktree_stays_belongs_to_a_question() {
        let codes = [
            "tree_dirty", "tree_dirty_unknown", "tree_proc", "tree_proc_claude", "tree_proc_desktop", "tree_proc_open", "tree_procs_unknown",
            "unread_sessions", "unread_desktop", "wt_session_unread", "tree_held_desktop", "tree_held_desktop_nodays", "tree_quiet_desktop",
            "tree_held_chat", "tree_held_chat_nodays", "tree_quiet_chat", "unread_chat", "tree_held_recent", "claimed", "unread_claim",
            "kept_by_you", "tree_locked", "tree_locked_reason", "tree_detached", "tree_no_head", "tree_ignored", "tree_release",
            "tree_release_unknown", "wt_ignored_unlisted", "wt_build_unreadable", "wt_nested_repo",
        ];
        for c in codes {
            let (q, _) = question(&Fact::new(c, &[]));
            assert!(QUESTIONS.contains(&q), "{c} answers no question");
        }
        assert_eq!(question(&Fact::new("something_new", &[])).0, "other");
    }

    #[test]
    fn only_a_set_read_in_full_and_empty_allows() {
        let c = |state: &str, found: Vec<Fact>| Check { q: "x".into(), who: String::new(), state: state.into(), found };
        assert!(allows(&[c("read", vec![]), c("absent", vec![]), c("off", vec![])]));
        for bad in ["unread", "skipped", "", "something else"] {
            assert!(!allows(&[c("read", vec![]), c(bad, vec![])]), "{bad}");
        }
        assert!(!allows(&[c("read", vec![Fact::new("tree_dirty", &[])])]));
        assert!(!allows(&[]), "no questions asked is no answer");
    }
}
