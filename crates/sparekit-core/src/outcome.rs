//! The four answers a scan gives about anything it finds, so "kept" never hides three
//! different things:
//!
//! - `candidate`: every check passed; it can go, and the page says what that costs.
//! - `protected`: something is using it, or it holds work: an agent, a process, a session,
//!   uncommitted changes, a finished package or a file kept only there, recent use, or the
//!   user's own "always keep".
//! - `missing`: sparekit couldn't check something it needs, so it doesn't offer it. This
//!   is its own answer: the fix is on sparekit's side or in a permission, not in the item.
//! - `review`: nothing is using it and nothing is unknown, but removing it isn't
//!   sparekit's call: a locked worktree, a cache its own tool cleans.

use crate::model::{Fact, Resource, Worktree};

/// Why something stays, in one word: the page has one line for each, with what would free
/// it. The first that holds is the reason given, from what moves last to what passes by itself.
pub const STAYS: &[&str] =
    &["you", "uncommitted", "use", "session", "needed", "holds", "unchecked", "yours", "little", "recent"];

fn stays(code: &str) -> &'static str {
    match code {
        "kept_by_you" | "kind_off" | "reach_off" => "you",
        "booted" | "emulator_running" | "devices_booted" | "procs_in_repo" | "model_open" | "wt_in_use" | "proc_window"
        | "proc_connected" | "proc_busy" | "proc_tty" | "proc_agent_inside" | "proc_self" | "proc_tests" | "proc_parent" | "sim_held"
        | "session_busy" | "session_running" | "temp_session_open" | "temp_in_use" | "files_open" | "claimed" => "use",
        "temp_session_idle" => "session",
        "used_by_avds" | "devices_with_apps" | "not_deletable" | "newest_support" | "version_used" | "version_default" | "version_newest"
        | "playwright_used" | "rust_default" => "needed",
        "release_files" | "not_ignored" | "tracked_files" | "build_local_files" | "wt_nested_repo" | "nested_repo" | "reach_kept" => "holds",
        "frees_little" | "frees_nothing" | "other_disk" => "little",
        "proc_young" => "recent",
        "session_no_record" | "session_unsaved" => "unchecked",
        c if missing(c) => "unchecked",
        c if c.ends_with("recent") => "recent",
        _ => "yours",
    }
}

/// When nothing but recent use keeps it: in how many days it can go, if left alone.
fn ready(facts: &[Fact]) -> Option<u32> {
    let left = |f: &Fact| {
        if stays(&f.code) != "recent" {
            return None;
        }
        let n = |k: &str| f.args.get(k)?.parse::<u32>().ok();
        Some(n("limit")?.saturating_sub(n("days")?).max(1))
    };
    facts.iter().map(left).collect::<Option<Vec<_>>>()?.into_iter().max()
}

fn first(reasons: &[&str]) -> Option<String> {
    STAYS.iter().find(|s| reasons.contains(s)).map(|s| s.to_string())
}

/// What its kind declares, said on the resource: what it frees, what can't come back, and
/// each holding's type, so every interface reads them from the report.
pub fn declare(r: &mut Resource) {
    let kind = crate::provider::kind(&r.kind);
    let stop = kind.is_some_and(|k| k.action == crate::provider::Action::Stop) || r.kind == "proc-session";
    r.frees = if stop { "memory" } else { "disk" }.into();
    // A simulator with no apps has only its settings to lose: that is all that can't come
    // back. Every other code of the kind applies as it is declared.
    let empty = r.loses.iter().any(|l| l.code == "device_empty");
    r.gone = kind
        .map(|k| {
            k.gone
                .iter()
                .filter(|c| match **c {
                    "gone_device" => !empty,
                    "gone_settings" => empty,
                    _ => true,
                })
                .map(|c| Fact::new(c, &[]))
                .collect()
        })
        .unwrap_or_default();
    let kind = r.kind.clone();
    for h in &mut r.holdings {
        h.ty = type_name(&kind, &h.code).into();
    }
}

/// A holding's type by its code, as the check that finds it declares it; one no check
/// declares is unknown when it says something couldn't be looked at, else review.
pub fn type_name(kind: &str, code: &str) -> &'static str {
    use crate::checks::Type;
    match crate::checks::type_of(kind, code) {
        Some(Type::Use) => "use",
        Some(Type::Value) => "value",
        Some(Type::Unknown) => "unknown",
        Some(Type::Review) => "review",
        None if missing(code) => "unknown",
        None => "review",
    }
}

/// The outcome of an item, why it stays and for how long.
pub fn mark_item(i: &mut Resource) {
    declare(i);
    i.outcome = of_item(i).into();
    if i.removable {
        (i.stays, i.ready_in_days) = (None, None);
        return;
    }
    // The reason given comes first, so every surface that shows one shows that one.
    i.holdings.sort_by_key(|b| STAYS.iter().position(|s| *s == stays(&b.code)));
    i.stays = first(&i.holdings.iter().map(|b| stays(&b.code)).collect::<Vec<_>>());
    i.ready_in_days = ready(&i.holdings);
}

/// The same for a worktree; `recent_days` is the limit its last touch is held to.
pub fn mark_worktree(w: &mut Worktree, recent_days: u32) {
    declare(w);
    w.outcome = of_worktree(w).into();
    (w.stays, w.ready_in_days) = (None, None);
    if w.removable {
        return;
    }
    let mut all: Vec<&str> = w.wt().kept_by.iter().map(|f| stays(&f.code)).collect();
    match w.wt().dirty {
        None => all.push("unchecked"),
        Some(n) if n > 0 => all.push("uncommitted"),
        _ => {}
    }
    if !w.wt().in_use.is_empty() {
        all.push("use");
    }
    if w.wt().in_use_unknown || w.wt().release_files_unknown {
        all.push("unchecked");
    }
    if let Some(h) = &w.wt().held {
        all.push(if h.by == "recent" { "recent" } else { "session" });
    }
    if !w.wt().release_files.is_empty() || (!w.wt().ignored_other.is_empty() && !w.wt().keeps_copy) {
        all.push("holds");
    }
    if all.is_empty() {
        all.push("yours"); // Locked, or commits that may be on no branch.
    }
    w.stays = first(&all);
    if w.holdings.len() == 1 {
        let held = w.wt().held.as_ref().filter(|h| h.by == "recent");
        w.ready_in_days = held.and_then(|h| h.days).map(|d| recent_days.saturating_sub(d as u32).max(1));
    }
}

pub(crate) fn missing(code: &str) -> bool {
    code.contains("unknown") || code.contains("unclear") || code.starts_with("unread_")
        || matches!(code, "evidence_unread" | "wt_session_unread" | "wt_ignored_unlisted" | "wt_build_unreadable" | "hf_layout" | "rust_no_default" | "no_rustup")
}

pub fn of_item(i: &Resource) -> &'static str {
    if i.removable {
        return "candidate";
    }
    // As the check that found each declares it; the core's own "couldn't look" by its name.
    let types: Vec<Option<crate::checks::Type>> = i.holdings.iter().map(|b| crate::checks::type_of(&i.kind, &b.code)).collect();
    use crate::checks::Type;
    if types.iter().any(|t| matches!(t, Some(Type::Use | Type::Value))) {
        "protected"
    } else if types.iter().zip(&i.holdings).any(|(t, b)| *t == Some(Type::Unknown) || (t.is_none() && missing(&b.code))) {
        "missing"
    } else {
        "review"
    }
}

pub fn of_worktree(w: &Worktree) -> &'static str {
    if w.removable {
        return "candidate";
    }
    let by_you = w.wt().kept_by.iter().any(|f| matches!(f.code.as_str(), "kept_by_you" | "reach_kept" | "kind_off" | "reach_off"));
    let finished = !w.wt().release_files.is_empty();
    if w.wt().dirty.is_some_and(|d| d > 0) || !w.wt().in_use.is_empty() || w.wt().held.is_some() || by_you || finished {
        "protected"
    } else if w.wt().dirty.is_none() || w.wt().in_use_unknown || w.wt().release_files_unknown || w.wt().kept_by.iter().any(|f| missing(&f.code)) {
        "missing"
    } else {
        "review"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Hold;

    fn item(codes: &[&str]) -> Resource {
        Resource { kind: "build-dir".into(), holdings: codes.iter().map(|c| Fact::new(c, &[])).collect(), ..Default::default() }
    }

    /// A built package or a file kept only in the build folder is work: kept, not a question.
    #[test]
    fn a_finished_package_is_protected() {
        assert_eq!(of_item(&item(&["release_files"])), "protected");
        assert_eq!(of_item(&item(&["build_local_files"])), "protected");
        assert_eq!(of_item(&item(&["release_files", "open_unknown"])), "protected");
    }

    #[test]
    fn in_use_wins_over_unknown_and_unknown_over_review() {
        assert_eq!(of_item(&Resource { removable: true, ..Default::default() }), "candidate");
        assert_eq!(of_item(&item(&["procs_unknown_repo", "procs_in_repo"])), "protected");
        assert_eq!(of_item(&item(&["nested_repo", "open_unknown"])), "missing");
        assert_eq!(of_item(&item(&["nested_repo"])), "review");
        assert_eq!(of_item(&item(&["cache_report_only"])), "review");
    }

    #[test]
    fn everything_that_protects_has_its_own_line() {
        let protects = crate::checks::ALL.iter().flat_map(|c| c.finds.iter()).filter(|(_, t)| matches!(t, crate::checks::Type::Use | crate::checks::Type::Value));
        for (c, _) in protects.filter(|(c, _)| !["wt_changes_stay", "wt_session_stays"].contains(c)) {
            assert!(!["yours", "unchecked"].contains(&stays(c)), "{c}");
        }
        for c in ["open_unknown", "age_unknown", "ndk_unclear", "unread_chat"] {
            assert_eq!(stays(c), "unchecked");
        }
    }

    #[test]
    fn the_day_it_can_go_is_said_only_when_nothing_else_keeps_it() {
        let recent = |d: &str, l: &str| Fact::new("repo_recent", &[("days", d.into()), ("limit", l.into())]);
        let mark = |b: Vec<Fact>| {
            let mut i = Resource { holdings: b, ..Default::default() };
            mark_item(&mut i);
            (i.stays.unwrap(), i.ready_in_days)
        };
        assert_eq!(mark(vec![recent("4", "30")]), ("recent".into(), Some(26)));
        assert_eq!(mark(vec![recent("4", "30"), recent("6", "7")]), ("recent".into(), Some(26)));
        assert_eq!(mark(vec![recent("4", "30"), Fact::new("release_files", &[])]), ("holds".into(), None));
        assert_eq!(mark(vec![recent("4", "30"), Fact::new("procs_in_repo", &[])]), ("use".into(), None));
        let mut w = Worktree::new_worktree(crate::model::WorktreeParts {
            dirty: Some(0),
            held: Some(Hold { by: "recent".into(), detail: String::new(), session: None, days: Some(2), lease: false }),
            ..Default::default()
        });
        w.holdings = vec![Fact::new("tree_held_recent", &[])];
        mark_worktree(&mut w, 7);
        assert_eq!((w.stays.as_deref(), w.ready_in_days), (Some("recent"), Some(5)));
        w.wt_mut().dirty = Some(1);
        w.holdings.push(Fact::new("tree_dirty", &[]));
        mark_worktree(&mut w, 7);
        assert_eq!((w.stays.as_deref(), w.ready_in_days), (Some("uncommitted"), None));
    }

    #[test]
    fn a_worktree_nothing_uses_and_nothing_hides_is_for_review() {
        use crate::model::WorktreeParts as P;
        let clean = P { dirty: Some(0), ..Default::default() };
        let w = |p: P| Worktree::new_worktree(p);
        assert_eq!(of_worktree(&w(P { locked: Some(String::new()), ..clean.clone() })), "review");
        assert_eq!(of_worktree(&w(P { dirty: None, ..clean.clone() })), "missing");
        assert_eq!(of_worktree(&w(P { dirty: Some(2), in_use_unknown: true, ..clean.clone() })), "protected");
        assert_eq!(of_worktree(&w(P { kept_by: vec![Fact::new("unread_chat", &[])], ..clean })), "missing");
    }
}
