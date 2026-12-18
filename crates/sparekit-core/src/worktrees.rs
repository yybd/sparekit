//! The worktree's declaration, in the format of every provider: its kind, the questions
//! asked of it, and the facts that answer each.
//!
//! A worktree is an `Item` like every resource, with its git in its part. It is still found
//! and judged by the engine's own pass (`discover`, `classify`), so this provider declares
//! and finds nothing: it isn't in `provider::ALL`, which runs. Its removal is the method
//! `worktree`, the core's transaction in `remove.rs`, as moving to the Trash is.

use crate::provider::{Action, Kind, Provider};

/// What the worktree provider itself asks. The core asks `processes` (a program working in
/// it), `claims` and `keep` of it, as of every resource it may remove.
pub const ASKS: &[&str] = &["changes", "sessions", "desktop", "chat", "recent", "git", "files"];

/// The facts that answer each question. `chat` is asked once for each holder whose list of
/// conversations sparekit reads, and its facts name the holder.
pub const ANSWERS: &[(&str, &[&str])] = &[
    ("changes", &["tree_dirty", "tree_dirty_unknown"]),
    ("processes", &["tree_proc", "tree_proc_claude", "tree_proc_desktop", "tree_proc_open", "tree_procs_unknown"]),
    ("sessions", &["unread_sessions"]),
    ("desktop", &["tree_held_desktop", "tree_held_desktop_nodays", "tree_quiet_desktop", "unread_desktop", "wt_session_unread"]),
    ("chat", &["tree_held_chat", "tree_held_chat_nodays", "tree_quiet_chat", "unread_chat"]),
    ("recent", &["tree_held_recent"]),
    ("git", &["tree_detached", "tree_locked", "tree_locked_reason", "tree_no_head"]),
    ("files", &["tree_ignored", "tree_release", "tree_release_unknown", "wt_build_unreadable", "wt_ignored_unlisted", "wt_nested_repo"]),
];

pub const PROVIDER: Provider = Provider {
    id: "worktrees",
    kinds: &[Kind { id: "worktree", name: "worktree", action: Action::Worktree, asks: ASKS }],
    // Its facts are worded with the engine's, some by more than a template can say.
    words: &[],
    answers: ANSWERS,
    needs: &[],
    on: |_| true,
    // Found by the engine's own pass, not here: see above.
    discover: |_| Vec::new(),
    find: |_, _| None,
};
