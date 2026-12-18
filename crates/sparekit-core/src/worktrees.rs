//! The worktree's declaration, in the format of every provider: its kind, the questions
//! asked of it, and the facts that answer each.
//!
//! A worktree is a `Resource` like every resource, with its git in its part. This provider runs
//! first: it finds every worktree under the scan's folders (`discover`), judges each
//! (`classify`) and measures it, and leaves them in `Look::worktrees` for the providers that
//! need them. Its removal is the method `worktree`, the core's transaction in `remove.rs`, as
//! moving to the Trash is.

use crate::classify::{classify, Ctx};
use crate::model::Worktree;
use crate::provider::{Action, Found, Kind, Look, Provider};
use crate::size::{measure_all, Tree};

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
    discover,
    find: |cfg, old| {
        let f = crate::discover::find_one(old.dir()).ok()?;
        Some(classify(&Ctx::new(cfg), &f)).filter(|w| w.same(old))
    },
};

/// Every worktree under the scan's folders, judged and measured.
fn discover(look: &mut Look) -> Found {
    let cfg = look.cfg;
    let (found, notes, prunable) = crate::discover::discover(cfg, &cfg.build_roots);
    look.notes.extend(notes);
    look.prunable = prunable;
    let own;
    let ctx = match look.ctx {
        Some(c) => c,
        None => {
            own = Ctx::new(cfg);
            &own
        }
    };
    let mut worktrees: Vec<Worktree> = crate::util::each(&found, |f| classify(ctx, f));
    if cfg.measure_size {
        // What stays keeps its size for some hours; what can go is measured again, with what
        // removing it frees.
        let mut new: Vec<&mut Worktree> = Vec::new();
        for w in worktrees.iter_mut() {
            match look.known.and_then(|k| k.of(&w.id, w.wt().last_touched)).filter(|_| !w.removable) {
                Some(s) => (w.size_bytes, w.sized_at, w.wt_mut().parts) = (Some(s.bytes), Some(s.at), s.parts),
                None => new.push(w),
            }
        }
        let paths: Vec<Tree> = new.iter().map(|w| Tree { path: w.dir().to_path_buf(), frees: w.removable }).collect();
        for (w, m) in new.into_iter().zip(measure_all(&paths)) {
            w.size_bytes = Some(m.bytes);
            w.sized_at = Some(look.now);
            w.frees_bytes = m.frees;
            w.wt_mut().parts = m.parts;
        }
    }
    worktrees.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.path.cmp(&b.path)));
    look.worktrees = worktrees.clone();
    worktrees.into_iter().map(|w| (w, None)).collect()
}
