//! Resource providers: one for each family of things that take disk space.
//!
//! A provider finds things and says what is true of each one. **It removes nothing and
//! decides nothing the engine doesn't check.** What it hands back is an `Item` with facts
//! and blockers; how something is removed is one of the engine's own closed list
//! (`Method`), carried out and recorded by the engine (`remove`).
//!
//! What the engine holds a provider to, here and not in the provider's own code:
//! - Everything it finds is of a kind it declared. Anything else is shown and never removed.
//! - **A provider that doesn't say `removes` only shows.** That is what a new one starts
//!   as; moving it to removing is a change of its own, with the owner's word.
//! - It runs after the providers it `needs`, and only when its part of the scan is on.
//! - The passes that follow every provider are the engine's: the user's "always keep", a
//!   claim from outside, sizes, and what removing really frees (`scan`).
//!
//! `docs/providers.md` has the interface on paper, against the two hard cases.

use crate::config::Config;
use crate::model::{DeviceScope, Item, Method, Worktree};
use std::path::PathBuf;

/// What a provider found: each item, and the folder to measure for its size.
pub type Found = Vec<(Item, Option<PathBuf>)>;

/// What a provider is given to look with, and where it says what it looked at.
pub struct Look<'a> {
    pub cfg: &'a Config,
    pub now: u64,
    /// The worktrees as the engine judged them, for a provider that `needs` them.
    pub worktrees: &'a [Worktree],
    /// What was looked at, for the scan's list of sources.
    pub scope: DeviceScope,
    pub notes: Vec<String>,
    /// The list of processes, when a provider read it: an error there is said once.
    pub procs: Result<Vec<(i32, String)>, String>,
}

impl<'a> Look<'a> {
    pub fn new(cfg: &'a Config, worktrees: &'a [Worktree]) -> Self {
        let mut scope = DeviceScope { simctl: "off".into(), ..Default::default() };
        scope.caches.state = "off".into();
        scope.ai.state = "off".into();
        Self { cfg, now: crate::util::now_secs(), worktrees, scope, notes: Vec::new(), procs: Ok(vec![]) }
    }
}

pub struct Provider {
    pub id: &'static str,
    /// Every kind of item it may find.
    pub kinds: &'static [&'static str],
    /// What it reads of others' results: `worktrees`, or another provider's id.
    pub needs: &'static [&'static str],
    /// The part of the scan the user can turn off.
    pub on: fn(&Config) -> bool,
    /// False: everything it finds is shown and nothing of it is ever removed.
    pub removes: bool,
    pub discover: fn(&mut Look) -> Found,
    /// One item as it is now, for the recheck before a removal. None when it is gone.
    pub find: fn(&Config, &Item) -> Option<Item>,
}

/// Every provider, in the order they run: one that needs another comes after it.
pub const ALL: &[&Provider] = &[
    &crate::caches::PROVIDER,
    &crate::ai::PROVIDER,
    &crate::agent_temp::PROVIDER,
    &crate::items::DEVICES,
    &crate::worktree_builds::PROVIDER,
];

/// Families the engine judges itself and that aren't providers yet: a worktree is its own
/// structure, and a process is stopped, not removed.
pub const BUILT_IN: &[&str] = &["worktree", "proc-emulator", "proc-simulator", "proc-dev", "proc-mcp", "proc-shell", "proc-session"];

pub fn of_kind(kind: &str) -> Option<&'static Provider> {
    ALL.iter().copied().find(|p| p.kinds.contains(&kind))
}

/// What the engine lets through of what a provider found.
pub fn admit(p: &Provider, found: &mut Found) {
    for (it, _) in found.iter_mut() {
        admit_one(p, it);
    }
}

pub fn admit_one(p: &Provider, it: &mut Item) {
    let declared = p.kinds.contains(&it.kind.as_str());
    debug_assert!(declared, "{} found a {}, which it didn't declare", p.id, it.kind);
    if !p.removes || !declared {
        it.method = Method::None;
    }
    it.removable = it.blockers.is_empty() && it.method != Method::None;
}

/// Everything every provider that is on finds.
pub fn discover_all(look: &mut Look) -> Found {
    let mut found = Found::new();
    let mut ran = vec!["worktrees"];
    for p in ALL.iter().filter(|p| (p.on)(look.cfg)) {
        // One that reads another's results has nothing to read when the other is off.
        if !p.needs.iter().all(|n| ran.contains(n)) {
            continue;
        }
        let mut v = (p.discover)(look);
        admit(p, &mut v);
        found.extend(v);
        ran.push(p.id);
    }
    found
}

/// One item as it is now, through the provider of its kind.
pub fn find(cfg: &Config, old: &Item) -> Option<Item> {
    let p = of_kind(&old.kind)?;
    let mut it = (p.find)(cfg, old)?;
    admit_one(p, &mut it);
    Some(it)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_one_provider_and_every_provider_kind_is_explained() {
        for (kind, _) in crate::items::KINDS {
            let n = ALL.iter().filter(|p| p.kinds.contains(kind)).count();
            assert_eq!(n, usize::from(!BUILT_IN.contains(kind)), "{kind}");
        }
        for p in ALL {
            for k in p.kinds {
                assert!(crate::items::KINDS.iter().any(|x| x.0 == *k), "{} declares {k}, which nothing explains", p.id);
            }
        }
    }

    #[test]
    fn a_provider_runs_after_what_it_needs() {
        for (i, p) in ALL.iter().enumerate() {
            for n in p.needs {
                assert!(*n == "worktrees" || ALL[..i].iter().any(|q| q.id == *n), "{} needs {n}, which doesn't run before it", p.id);
            }
        }
        let mut ids: Vec<_> = ALL.iter().map(|p| p.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len());
    }

    /// The default for a new provider, held by the engine: whatever it says of its items,
    /// none of them can be removed.
    #[test]
    fn a_provider_that_only_shows_can_hand_out_nothing_removable() {
        fn none(_: &mut Look) -> Found {
            vec![]
        }
        let shows = Provider { id: "new", kinds: &["cache"], needs: &[], on: |_| true, removes: false, discover: none, find: |_, _| None };
        let mut it = Item { kind: "cache".into(), method: Method::Trash, removable: true, ..Default::default() };
        admit_one(&shows, &mut it);
        assert!(!it.removable && it.method == Method::None);

        let removes = Provider { removes: true, ..shows };
        let mut it = Item { kind: "cache".into(), method: Method::Trash, ..Default::default() };
        admit_one(&removes, &mut it);
        assert!(it.removable);
        let mut kept = Item { kind: "cache".into(), method: Method::Trash, blockers: vec![crate::model::Fact::new("recent", &[])], ..Default::default() };
        admit_one(&removes, &mut kept);
        assert!(!kept.removable, "a blocker stays a blocker");
    }
}
