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
    let agent = ("agent", crate::holders::name(&h.by).to_string());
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
        "action" => "what may be done with it".into(),
        "use" => "a program using it now".into(),
        "made_by" => "the session that made it".into(),
        "needed" => "something that needs it".into(),
        "work" => "files that aren't rebuilt".into(),
        "worth" => "frees too little to be worth it".into(),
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

// ---- Items: the same rule, from what each kind declares (`provider::Kind`). ----

/// The questions asked of an item, in the order they are shown. `action` holds why a kind
/// only shown is only shown; `other` a reason no question owns, which keeps it like any.
pub const ITEM_QUESTIONS: &[&str] = &["action", "use", "made_by", "recent", "needed", "work", "keep", "claims", "worth", "other"];

/// The question a reason that keeps an item answers.
pub fn item_question(f: &Fact) -> String {
    let c = f.code.as_str();
    let q = match c {
        "evidence_unread" => return f.args.get("q").cloned().unwrap_or_else(|| "other".into()),
        "booted" | "emulator_running" | "devices_booted" | "procs_in_repo" | "model_open" | "files_open" | "temp_in_use"
        | "open_unknown" | "procs_unknown" | "procs_unknown_repo" | "proc_window" | "proc_connected" | "proc_busy" | "proc_tty"
        | "proc_tests" | "proc_self" | "session_busy" | "session_running" | "wt_in_use" => "use",
        "temp_session_open" | "temp_session_idle" | "temp_sessions_unknown" | "proc_parent" | "proc_agent_inside"
        | "session_no_record" | "session_unsaved" => "made_by",
        "recent" | "repo_recent" | "installed_recent" | "model_recent" | "wt_recent" | "wt_session_recent" | "proc_young"
        | "age_unknown" | "proc_age_unknown" | "temp_unknown" => "recent",
        "used_by_avds" | "devices_with_apps" | "newest_support" | "version_used" | "version_default" | "version_newest"
        | "version_globals" | "playwright_used" | "playwright_unclear" | "rust_default" | "rust_no_default" | "no_rustup"
        | "ndk_unclear" | "sdk_unclear" | "version_unclear" | "not_deletable" | "model_imported" | "hf_layout" | "device_yours" => "needed",
        "release_files" | "release_files_unknown" | "not_ignored" | "tracked_files" | "build_local_files" | "nested_repo"
        | "build_unread_unknown" | "wt_nested_repo" | "wt_changes_stay" | "wt_session_stays" | "wt_build_unreadable"
        | "wt_ignored_unlisted" => "work",
        "kept_by_you" => "keep",
        "claimed" | "unread_claim" => "claims",
        "frees_little" | "frees_nothing" | "other_disk" | "no_trash" => "worth",
        c if c.ends_with("_report_only") => "action",
        _ => "other",
    };
    q.into()
}

/// The engine's own question for an item that has a place on disk: does a program have a
/// file open in it now. Asked of every item its kind lets go, after the provider's look.
pub fn ask_use(it: &mut crate::model::Item, open: &Result<Vec<crate::hosts::CwdProc>, String>) {
    let removing = crate::provider::kind(&it.kind).is_some_and(|k| k.action != crate::provider::Action::Show);
    let Some(p) = it.path.clone().filter(|_| removing && it.method != crate::model::Method::None) else { return };
    if it.blockers.iter().any(|b| item_question(b) == "use") {
        return;
    }
    match open {
        Ok(list) => {
            if let Some(x) = crate::hosts::using(list, &p) {
                it.blockers.push(Fact::new("files_open", &[("command", x.command.clone()), ("pid", x.pid.to_string())]));
            }
        }
        Err(_) if it.blockers.is_empty() => it.blockers.push(Fact::new("open_unknown", &[])),
        Err(_) => {}
    }
    it.removable &= it.blockers.is_empty();
}

/// The evidence set of an item: every question its kind's action and its provider ask,
/// with where the answer came from and what it found.
pub fn of_item(cfg: &crate::config::Config, it: &crate::model::Item, open: &Result<Vec<crate::hosts::CwdProc>, String>) -> Vec<Check> {
    let Some(kind) = crate::provider::kind(&it.kind) else {
        return vec![Check { q: "action".into(), state: "unread".into(), ..Default::default() }];
    };
    let mut out: Vec<Check> = kind.questions().into_iter().map(|q| Check { q: q.into(), state: "read".into(), ..Default::default() }).collect();
    for c in out.iter_mut() {
        match c.q.as_str() {
            // The engine looks in the folder; without one, only the provider can answer.
            "use" if it.path.is_some() => {
                c.state = if !cfg.check_processes { "off" } else if open.is_err() { "unread" } else { "read" }.into();
            }
            "use" if !kind.asks.contains(&"use") => c.state = "unread".into(),
            "worth" if !cfg.measure_size => c.state = "off".into(),
            _ => {}
        }
    }
    for f in &it.blockers {
        let q = item_question(f);
        let i = match out.iter().position(|c| c.q == q) {
            Some(i) => i,
            None => {
                out.push(Check { q: q.clone(), state: "read".into(), ..Default::default() });
                out.len() - 1
            }
        };
        let c = &mut out[i];
        if crate::outcome::missing(&f.code) {
            c.state = "unread".into();
        }
        if !c.found.contains(f) {
            c.found.push(f.clone());
        }
    }
    out.sort_by_key(|c| ITEM_QUESTIONS.iter().position(|q| *q == c.q).unwrap_or(ITEM_QUESTIONS.len()));
    out
}

/// The set, and what it allows: an item stays when any question wasn't read or found something.
pub fn settle_item(cfg: &crate::config::Config, it: &mut crate::model::Item, open: &Result<Vec<crate::hosts::CwdProc>, String>) {
    it.evidence = of_item(cfg, it, open);
    if it.removable && !allows(&it.evidence) {
        for c in it.evidence.iter().filter(|c| !c.clear() && c.found.is_empty()) {
            it.blockers.push(Fact::new("evidence_unread", &[("q", c.q.clone())]));
        }
        it.removable = false;
        it.evidence = of_item(cfg, it, open);
    }
    debug_assert_eq!(
        it.removable,
        it.method != crate::model::Method::None && allows(&it.evidence),
        "{} {}: the verdict and the evidence disagree: {:?}",
        it.kind,
        it.name,
        it.evidence
    );
}

/// A question of an item in English: as a worktree's, but "recent" is use, not work.
pub fn item_en(c: &Check) -> String {
    let s = en(c);
    match s.strip_prefix("recent work in it: ") {
        Some(rest) if c.q == "recent" => format!("recent use: {rest}"),
        _ => s,
    }
}

/// Both, for one item looked at again before it is removed.
pub fn judge_item(cfg: &crate::config::Config, it: &mut crate::model::Item, open: &Result<Vec<crate::hosts::CwdProc>, String>) {
    ask_use(it, open);
    settle_item(cfg, it, open);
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

    fn trash_item(kind: &str, path: Option<&str>) -> crate::model::Item {
        crate::model::Item {
            kind: kind.into(),
            name: "x".into(),
            path: path.map(std::path::PathBuf::from),
            method: crate::model::Method::Trash,
            removable: true,
            ..Default::default()
        }
    }

    #[test]
    fn an_item_answers_every_question_its_kind_declares() {
        let cfg = crate::config::Config::isolated("/nonexistent".into());
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        judge_item(&cfg, &mut it, &Ok(vec![]));
        let qs: Vec<&str> = it.evidence.iter().map(|c| c.q.as_str()).collect();
        assert_eq!(qs, ["use", "recent", "work", "keep", "claims", "worth"]);
        assert!(it.removable, "{:?}", it.evidence);

        // A program with a file open in it: the engine's own question finds it.
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        let p = crate::hosts::CwdProc { pid: 1, command: "cargo".into(), cwd: "/nowhere/target/debug/x".into(), fd: "3r".into() };
        judge_item(&cfg, &mut it, &Ok(vec![p]));
        assert!(!it.removable && it.blockers[0].code == "files_open");
        assert_eq!(it.evidence[0].found.len(), 1);
    }

    #[test]
    fn an_item_whose_question_was_not_read_stays() {
        let cfg = crate::config::Config::isolated("/nonexistent".into());
        // The list of open files couldn't be read.
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        judge_item(&cfg, &mut it, &Err("lsof failed".into()));
        assert!(!it.removable);
        assert_eq!(it.evidence[0].state, "unread");
        // No place on disk, and its kind doesn't ask itself: no one answered "use".
        let mut it = trash_item("android-image", None);
        judge_item(&cfg, &mut it, &Ok(vec![]));
        assert!(!it.removable && it.blockers.iter().any(|b| b.code == "evidence_unread"), "{:?}", it.blockers);
    }

    #[test]
    fn a_kind_only_shown_is_asked_nothing_and_never_goes() {
        let cfg = crate::config::Config::isolated("/nonexistent".into());
        let mut it = trash_item("cache", Some("/nowhere/cache"));
        (it.method, it.removable) = (crate::model::Method::None, false);
        it.blockers.push(Fact::new("cache_report_only", &[("tool", "npm".into())]));
        judge_item(&cfg, &mut it, &Ok(vec![]));
        assert_eq!(it.evidence.len(), 1);
        assert_eq!(it.evidence[0].q, "action");
        assert!(!it.removable);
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
