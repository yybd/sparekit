//! The four answers a scan gives about anything it finds, so "kept" never hides three
//! different things:
//!
//! - `candidate`: every check passed; it can go, and the page says what that costs.
//! - `protected`: something is using it, or it holds work: an agent, a process, a session,
//!   uncommitted changes, recent use, or the user's own "always keep".
//! - `missing`: sparekit couldn't check something it needs, so it doesn't offer it. This
//!   is its own answer: the fix is on sparekit's side or in a permission, not in the item.
//! - `review`: nothing is using it and nothing is unknown, but removing it isn't
//!   sparekit's call: a finished package, a locked worktree, a cache its own tool cleans.

use crate::model::{Item, Worktree};

const PROTECTED: &[&str] = &[
    "booted", "emulator_running", "devices_booted", "procs_in_repo", "model_open", "wt_in_use", "proc_window",
    "proc_connected", "proc_busy", "proc_tty", "proc_agent_inside", "proc_self", "proc_tests", "proc_parent", "recent", "model_recent",
    "repo_recent", "installed_recent", "wt_recent", "wt_session_recent", "proc_young", "used_by_avds",
    "devices_with_apps", "newest_support", "version_used", "version_newest", "playwright_used", "rust_default",
    "kept_by_you", "wt_changes_stay", "wt_session_stays", "temp_session_open", "temp_session_idle", "temp_in_use", "files_open",
];

fn missing(code: &str) -> bool {
    code.contains("unknown") || code.contains("unclear") || code.starts_with("unread_")
        || matches!(code, "wt_session_unread" | "wt_ignored_unlisted" | "wt_build_unreadable" | "hf_layout" | "rust_no_default" | "no_rustup" | "no_trash")
}

pub fn of_item(i: &Item) -> &'static str {
    if i.removable {
        return "candidate";
    }
    let codes: Vec<&str> = i.blockers.iter().map(|b| b.code.as_str()).collect();
    if codes.iter().any(|c| PROTECTED.contains(c)) {
        "protected"
    } else if codes.iter().any(|c| missing(c)) {
        "missing"
    } else {
        "review"
    }
}

pub fn of_worktree(w: &Worktree) -> &'static str {
    if w.removable {
        return "candidate";
    }
    let by_you = w.kept_by.iter().any(|f| f.code == "kept_by_you");
    if w.dirty.is_some_and(|d| d > 0) || !w.in_use.is_empty() || w.held.is_some() || by_you {
        "protected"
    } else if w.dirty.is_none() || w.in_use_unknown || w.release_files_unknown || w.kept_by.iter().any(|f| missing(&f.code)) {
        "missing"
    } else {
        "review"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Fact;

    fn item(codes: &[&str]) -> Item {
        Item { blockers: codes.iter().map(|c| Fact::new(c, &[])).collect(), ..Default::default() }
    }

    #[test]
    fn in_use_wins_over_unknown_and_unknown_over_review() {
        assert_eq!(of_item(&Item { removable: true, ..Default::default() }), "candidate");
        assert_eq!(of_item(&item(&["procs_unknown_repo", "procs_in_repo"])), "protected");
        assert_eq!(of_item(&item(&["release_files", "open_unknown"])), "missing");
        assert_eq!(of_item(&item(&["release_files"])), "review");
        assert_eq!(of_item(&item(&["cache_report_only"])), "review");
    }

    #[test]
    fn a_worktree_nothing_uses_and_nothing_hides_is_for_review() {
        let clean = Worktree { dirty: Some(0), ..Default::default() };
        assert_eq!(of_worktree(&Worktree { locked: Some(String::new()), ..clean.clone() }), "review");
        assert_eq!(of_worktree(&Worktree { dirty: None, ..clean.clone() }), "missing");
        assert_eq!(of_worktree(&Worktree { dirty: Some(2), in_use_unknown: true, ..clean.clone() }), "protected");
        let unread = Worktree { kept_by: vec![Fact::new("unread_codex", &[])], ..clean };
        assert_eq!(of_worktree(&unread), "missing");
    }
}
