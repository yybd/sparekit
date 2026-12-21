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
use crate::model::{Answer, Fact, Hold, Worktree};

/// Every question asked of a worktree, in the order they are shown. `chat` is asked once for
/// each agent whose list of conversations sparekit reads.
pub const QUESTIONS: &[&str] = &["changes", "processes", "sessions", "desktop", "chat", "claims", "keep", "recent", "git", "files", "action"];

/// The question a reason answers, and the agent it is about, if it is one agent's.
pub fn question(f: &Fact) -> (&'static str, String) {
    let c = f.code.as_str();
    let agent = || f.args.get("agent").cloned().unwrap_or_default();
    // As the check that found it declares.
    match crate::checks::finder("worktree", c).map(|k| k.question) {
        // Asked once for each holder whose records of that kind are read.
        Some(q @ ("chat" | "sessions" | "desktop")) => (q, agent()),
        Some(q) => (q, String::new()),
        None => {
            debug_assert!(false, "a worktree has the fact {c}, which nobody declares");
            ("other", String::new())
        }
    }
}

/// What `hold` says as a reason: the same words the worktree's own reason uses.
pub fn hold_fact(h: &Hold, quiet_days: u64) -> Fact {
    let who = if h.lease { "desktop" } else { "chat" };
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
pub fn of(ctx: &Ctx, w: &Worktree, holds: &[Hold], quiet_days: u64, looked_at_files: bool) -> Vec<Answer> {
    let cfg = ctx.cfg;
    let h = &ctx.hosts;
    let has = |code: &str| w.holdings.iter().any(|b| b.code == code);
    let check = |q: &str, who: &str, state: &str| Answer { q: q.into(), who: who.into(), state: state.into(), found: vec![] };
    let mut out = vec![
        check("changes", "", if w.wt().dirty.is_none() { "unread" } else { "read" }),
        check("processes", "", if !cfg.check_processes { "off" } else if w.wt().in_use_unknown { "unread" } else { "read" }),
    ];
    // Every holder's records, each a question of its own: the check on programs' records.
    for l in &h.looked {
        let (name, state) = (l.name.to_string(), l.state);
        let q = match l.what {
            "sessions" => "sessions",
            "leases" => "desktop",
            "chats" => "chat",
            _ => continue,
        };
        let unread = state == "unread" || (q == "desktop" && w.holdings.iter().any(|b| b.code == "wt_session_unread" && b.args.get("agent") == Some(&name)));
        out.push(check(q, &name, if unread { "unread" } else { state }));
    }
    out.push(check("claims", "", if ctx.claims.unread.is_empty() { "read" } else { "unread" }));
    out.push(check("keep", "", "read"));
    // A limit of no days is an answer: nothing is recent by it.
    out.push(check("recent", "", "read"));
    out.push(check("git", "", "read"));
    let files_unread = ["wt_ignored_unlisted", "wt_build_unreadable", "tree_release_unknown"].iter().any(|c| has(c));
    out.push(check("files", "", if files_unread { "unread" } else if looked_at_files { "read" } else { "skipped" }));

    let put = |f: Fact, out: &mut Vec<Answer>| {
        let (q, who) = question(&f);
        match out.iter_mut().find(|c| c.q == q && (!matches!(q, "chat" | "sessions" | "desktop") || c.who == who)) {
            // One conversation in two folders of the worktree is still one conversation.
            Some(c) if c.found.contains(&f) => {}
            Some(c) => c.found.push(f),
            None => out.push(Answer { q: q.into(), who, state: "read".into(), found: vec![f] }),
        }
    };
    // Every session that holds it, not only the one `held` names.
    for hold in holds {
        put(hold_fact(hold, quiet_days), &mut out);
    }
    for b in &w.holdings {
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
pub fn en(c: &Answer) -> String {
    let q = match c.q.as_str() {
        "changes" => "uncommitted changes".to_string(),
        "processes" => "programs working in it".into(),
        "sessions" => format!("running {} sessions", c.who),
        "desktop" => format!("{} sessions that hold worktrees", c.who),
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
pub fn allows(set: &[Answer]) -> bool {
    !set.is_empty() && set.iter().all(Answer::clear)
}

/// A worktree whose set doesn't allow it stays, whatever else was concluded: the question
/// that wasn't answered is the reason.
pub fn apply(w: &mut Worktree) {
    if w.removable && !allows(&w.evidence) {
        for c in w.evidence.iter().filter(|c| !c.clear()) {
            let q = if c.who.is_empty() { c.q.clone() } else { format!("{} ({})", c.q, c.who) };
            w.holdings.push(Fact::new("evidence_unread", &[("q", q)]));
        }
        w.removable = false;
    }
}

// ---- Items: the same rule, from what each kind declares (`provider::Kind`). ----

/// The questions asked of an item, in the order they are shown. `action` holds why a kind
/// only shown is only shown; `other` a reason no question owns, which keeps it like any.
pub const ITEM_QUESTIONS: &[&str] = &["action", "use", "made_by", "recent", "needed", "work", "keep", "claims", "worth", "other"];

/// The question a fact about an item answers, as the check that found it declares. A fact
/// no check declared is a question of its own, `other`, and keeps the item like any.
pub fn item_question(kind: &str, f: &Fact) -> String {
    if f.code == "evidence_unread" {
        return f.args.get("q").cloned().unwrap_or_else(|| "other".into());
    }
    match crate::checks::finder(kind, &f.code) {
        Some(c) => c.question.into(),
        None => {
            debug_assert!(false, "a {kind} has the fact {}, which no check of it declares", f.code);
            "other".into()
        }
    }
}

/// How far a check was looked into, for the evidence set: `read`, `unread` or `off`.
fn state(c: &crate::checks::CheckDecl, cfg: &crate::config::Config, it: &crate::model::Resource, open: &Result<Vec<crate::hosts::CwdProc>, String>) -> &'static str {
    use crate::checks::Look;
    let looked = || it.looked.iter().any(|l| l == c.id);
    match (c.id, c.look) {
        ("open", _) if !cfg.check_processes => "off",
        ("open", _) if open.is_err() => "unread",
        // Nothing to be open in: unanswered.
        ("open", _) if it.path.is_none() => "unread",
        ("worth", _) if !cfg.measure_size && !looked() => "off",
        // What the core looks at, and what the scan gathers across resources.
        (_, Look::Core(_)) | ("inside" | "report_only", _) => "read",
        _ if looked() => "read",
        _ => "unread",
    }
}

/// The evidence set of an item: every check that applies to it, by the question each is
/// shown under, with how far it was looked into and what it found.
pub fn of_item(cfg: &crate::config::Config, it: &crate::model::Resource, open: &Result<Vec<crate::hosts::CwdProc>, String>) -> Vec<Answer> {
    let Some(kind) = crate::provider::kind(&it.kind) else {
        return vec![Answer { q: "action".into(), state: "unread".into(), ..Default::default() }];
    };
    let mut checks = crate::checks::of(kind);
    // Something with no place on disk has its use answered by its kind's own check, if it
    // chose one.
    if it.path.is_none() && checks.iter().any(|c| c.id != "open" && c.question == "use" && c.applies == crate::checks::Applies::Chosen) {
        checks.retain(|c| c.id != "open");
    }
    // A question is the core's when every check under it is: it is never "skipped".
    let core = |q: &str| checks.iter().filter(|c| c.question == q).all(|c| state(c, cfg, it, open) != "unread" || matches!(c.look, crate::checks::Look::Core(_)));
    let mut out: Vec<Answer> = Vec::new();
    for c in &checks {
        let s = state(c, cfg, it, open);
        match out.iter_mut().find(|x| x.q == c.question) {
            Some(x) => {
                // The least looked-into of its checks is the question's.
                let rank = |s: &str| ["read", "off", "unread"].iter().position(|r| *r == s).unwrap_or(2);
                if rank(s) > rank(&x.state) {
                    x.state = s.into();
                }
            }
            None => out.push(Answer { q: c.question.into(), state: s.into(), ..Default::default() }),
        }
    }
    let engine: Vec<String> = out.iter().filter(|c| c.state != "unread" && core(&c.q)).map(|c| c.q.clone()).collect();
    let is_engine = |q: &str| engine.iter().any(|e| e == q);
    for f in &it.holdings {
        let q = item_question(&it.kind, f);
        let i = match out.iter().position(|c| c.q == q) {
            Some(i) => i,
            None => {
                out.push(Answer { q: q.clone(), state: "read".into(), ..Default::default() });
                out.len() - 1
            }
        };
        let c = &mut out[i];
        // Something found is an answer, unless what it says is that it couldn't look.
        c.state = if crate::outcome::missing(&f.code) { "unread" } else if c.state == "unread" && !is_engine(&c.q) { "read" } else { c.state.as_str() }.into();
        if !c.found.contains(f) {
            c.found.push(f.clone());
        }
    }
    // A question not looked into because something else already keeps it.
    if out.iter().any(|c| !c.found.is_empty()) {
        for c in out.iter_mut().filter(|c| c.state == "unread" && c.found.is_empty() && !is_engine(&c.q)) {
            c.state = "skipped".into();
        }
    }
    out.sort_by_key(|c| ITEM_QUESTIONS.iter().position(|q| *q == c.q).unwrap_or(ITEM_QUESTIONS.len()));
    out
}

/// The set, and what it allows: an item stays when any question wasn't read or found something.
pub fn settle_item(cfg: &crate::config::Config, it: &mut crate::model::Resource, open: &Result<Vec<crate::hosts::CwdProc>, String>) {
    if let Some(k) = crate::provider::kind(&it.kind) {
        debug_assert!(it.loses.iter().all(|l| k.loses.contains(&l.code.as_str())), "a {} says it loses {:?}, which its kind doesn't declare", k.id, it.loses);
        debug_assert!(it.comes_back.code.is_empty() || k.comes_back.contains(&it.comes_back.code.as_str()), "a {} comes back by {}, which its kind doesn't declare", k.id, it.comes_back.code);
    }
    let facts = crate::checks::Facts { cfg, open, claims: None };
    crate::checks::ask_off(it, &facts);
    crate::checks::ask_here(it, &facts);
    it.evidence = of_item(cfg, it, open);
    if it.removable && !allows(&it.evidence) {
        for c in it.evidence.iter().filter(|c| !c.clear() && c.found.is_empty()) {
            it.holdings.push(Fact::new("evidence_unread", &[("q", c.q.clone())]));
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
pub fn item_en(c: &Answer) -> String {
    let s = en(c);
    match s.strip_prefix("recent work in it: ") {
        Some(rest) if c.q == "recent" => format!("recent use: {rest}"),
        _ => s,
    }
}

/// Both, for one item looked at again before it is removed.
pub fn judge_item(cfg: &crate::config::Config, it: &mut crate::model::Resource, open: &Result<Vec<crate::hosts::CwdProc>, String>) {
    crate::checks::ask_again(it, &crate::checks::Facts { cfg, open, claims: None });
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
            "kept_by_you", "not_here", "tree_locked", "tree_locked_reason", "tree_detached", "tree_no_head", "tree_ignored", "tree_release",
            "tree_release_unknown", "wt_ignored_unlisted", "wt_build_unreadable", "wt_nested_repo",
        ];
        for c in codes {
            let (q, _) = question(&Fact::new(c, &[]));
            assert!(QUESTIONS.contains(&q), "{c} answers no question");
        }
    }

    /// A fact nobody declared stops a test build; in a release it is a question of its own,
    /// which keeps the worktree.
    #[test]
    #[should_panic(expected = "nobody declares")]
    fn a_worktree_fact_nobody_declares_stops_a_test_build() {
        question(&Fact::new("something_new", &[]));
    }

    fn trash_item(kind: &str, path: Option<&str>) -> crate::model::Resource {
        crate::model::Resource {
            kind: kind.into(),
            name: "x".into(),
            path: path.map(std::path::PathBuf::from),
            method: crate::model::Method::Trash,
            removable: true,
            ..Default::default()
        }
    }

    /// A question its provider declared and didn't look into holds: the resource is unknown.
    #[test]
    // Unix only: the item's method is open on Unix and not yet on Windows (stage 9.3).
    #[cfg(unix)]
    fn a_check_that_was_not_answered_is_unknown() {
        let cfg = crate::config::Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        it.looked_at(&["proc_inside", "recent"]);
        judge_item(&cfg, &mut it, &Ok(vec![]));
        assert!(!it.removable);
        let work = it.evidence.iter().find(|c| c.q == "work").unwrap();
        assert_eq!(work.state, "unread");
        assert_eq!(crate::outcome::of_item(&it), "missing", "{:?}", it.holdings);
    }

    /// A check the settings turn off wasn't looked at either.
    #[test]
    // Unix only: the item's method is open on Unix and not yet on Windows (stage 9.3).
    #[cfg(unix)]
    fn a_check_turned_off_is_unknown() {
        let mut cfg = crate::config::Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        cfg.check_processes = false;
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        it.looked_at(&["proc_inside", "recent", "work"]);
        judge_item(&cfg, &mut it, &Ok(vec![]));
        assert!(!it.removable);
        assert!(it.holdings.iter().any(|b| b.code == "evidence_unread" && b.args["q"] == "use"), "{:?}", it.holdings);
        assert_eq!(crate::outcome::of_item(&it), "missing", "{:?}", it.holdings);
    }

    #[test]
    // Unix only: the item's method is open on Unix and not yet on Windows (stage 9.3).
    #[cfg(unix)]
    fn an_item_answers_every_question_its_kind_declares() {
        let cfg = crate::config::Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        it.looked_at(&["proc_inside", "recent", "work"]);
        judge_item(&cfg, &mut it, &Ok(vec![]));
        let qs: Vec<&str> = it.evidence.iter().map(|c| c.q.as_str()).collect();
        assert_eq!(qs, ["action", "use", "recent", "work", "keep", "claims", "worth"]);
        assert!(it.removable, "{:?}", it.evidence);

        // A program with a file open in it: the engine's own question finds it.
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        let p = crate::hosts::CwdProc { pid: 1, command: "cargo".into(), cwd: "/nowhere/target/debug/x".into(), fd: "3r".into() };
        judge_item(&cfg, &mut it, &Ok(vec![p]));
        assert!(!it.removable && it.holdings[0].code == "files_open");
        assert_eq!(it.evidence.iter().find(|c| c.q == "use").unwrap().found.len(), 1);
    }

    #[test]
    // Unix only: the item's method is open on Unix and not yet on Windows (stage 9.3).
    #[cfg(unix)]
    fn an_item_whose_question_was_not_read_stays() {
        let cfg = crate::config::Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        // The list of open files couldn't be read.
        let mut it = trash_item("build-dir", Some("/nowhere/target"));
        judge_item(&cfg, &mut it, &Err("lsof failed".into()));
        assert!(!it.removable);
        assert_eq!(it.evidence.iter().find(|c| c.q == "use").unwrap().state, "unread");
        // No place on disk, and its kind doesn't ask itself: no one answered "use".
        let mut it = trash_item("android-image", None);
        judge_item(&cfg, &mut it, &Ok(vec![]));
        assert!(!it.removable && it.holdings.iter().any(|b| b.code == "evidence_unread"), "{:?}", it.holdings);
    }

    #[test]
    fn a_kind_only_shown_is_asked_only_why_and_whether_it_is_off_and_never_goes() {
        let cfg = crate::config::Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        let mut it = trash_item("cache", Some("/nowhere/cache"));
        (it.method, it.removable) = (crate::model::Method::None, false);
        it.holdings.push(Fact::new("cache_report_only", &[("tool", "npm".into())]));
        judge_item(&cfg, &mut it, &Ok(vec![]));
        let qs: Vec<&str> = it.evidence.iter().map(|c| c.q.as_str()).collect();
        assert_eq!(qs, ["action", "keep"]);
        assert!(!it.removable);
    }

    #[test]
    fn only_a_set_read_in_full_and_empty_allows() {
        let c = |state: &str, found: Vec<Fact>| Answer { q: "x".into(), who: String::new(), state: state.into(), found };
        assert!(allows(&[c("read", vec![]), c("absent", vec![])]));
        for bad in ["unread", "off", "skipped", "", "something else"] {
            assert!(!allows(&[c("read", vec![]), c(bad, vec![])]), "{bad}");
        }
        assert!(!allows(&[c("read", vec![Fact::new("tree_dirty", &[])])]));
        assert!(!allows(&[]), "no questions asked is no answer");
    }
}
