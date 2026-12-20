//! The worktree's declaration, in the format of every provider: its kind, the questions
//! asked of it, and the facts that answer each.
//!
//! A worktree is a `Resource` like every resource, with its git in its part. This provider runs
//! first: it finds every worktree under the scan's folders (`discover`), judges each
//! (`classify`) and measures it, and leaves them in `Look::worktrees` for the providers that
//! need them. Its removal is the method `worktree`, the core's transaction in `remove.rs`, as
//! moving to the Trash is.
//!
//! Source: git. Every repo found under the scan's folders (up to 6 levels deep) and the
//!   agents' own worktree folders (3 deep), each asked `git worktree list --porcelain`.
//! Source absent: a scan folder that isn't there is skipped, with a note saying so. With no
//!   git, every repo found gets a note with git's error, and no worktree is listed.
//! Source unreadable: a folder that can't be listed is passed over in silence; a repo whose
//!   list git can't give gets a note naming it and the error, and none of its worktrees.
//! Doesn't see: a repo's main worktree, never removed; one git calls prunable or whose folder
//!   is gone, only counted; worktrees outside the scan's and agents' folders; repos deeper
//!   than the walk, inside hidden folders, behind a link, or under `node_modules`, `target`,
//!   `build`, `dist`, `DerivedData`, `Pods`, `venv`, `vendor` or `Library`.
//! Tested by: tests/worktrees.rs the_scan_says_what_it_looked_at, worktree_outside_the_roots_is_not_listed,
//!   merged_clean_worktree_is_removed_and_logged;
//!   tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine

use crate::classify::{classify, Ctx};
use crate::model::Worktree;
use crate::provider::{Action, Found, Kind, Look, Provider};
use crate::size::{measure_all, Tree};

/// What the worktree provider itself asks. The core asks `processes` (a program working in
/// it), `claims` and `keep` of it, as of every resource it may remove.
pub const CHECKS: &[&str] = &["tree_changes", "tree_processes", "tree_sessions", "tree_desktop", "tree_chat", "tree_recent", "tree_git", "tree_files"];


pub const PROVIDER: Provider = Provider {
    id: "worktrees",
    kinds: &[
        // Found from: git's own list of the worktrees of each repo under the scan's folders.
        // The owner's word: none.
        // Tested by: tests/worktrees.rs merged_clean_worktree_is_removed_and_logged,
        //   worktree_outside_the_roots_is_not_listed
        Kind { id: "worktree", name: "worktree", action: Action::Worktree, checks: CHECKS, loses: &[], comes_back: &[], gone: &["gone_nothing"] },
        crate::worktree_builds::KIND_DECL,
    ],
    // A worktree's facts are worded with the engine's, some by more than a template can say;
    // its build folders' here.
    words: crate::worktree_builds::WORDS,
    needs: &[],
    on: |_| true,
    discover,
    find: |cfg, old| {
        if old.kind == crate::worktree_builds::KIND {
            return crate::worktree_builds::find(cfg, old);
        }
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
    let mut out: Found = worktrees.into_iter().map(|w| (w, None)).collect();
    // The build folders inside the worktrees that stay: the same source.
    out.extend(crate::worktree_builds::found(look));
    out
}
