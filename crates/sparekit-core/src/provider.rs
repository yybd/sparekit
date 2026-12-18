//! Resource providers: one for each family of things that take disk space.
//!
//! A provider finds things and says what is true of each one. **It removes nothing and
//! decides nothing the engine doesn't check.** What it hands back is an `Item` with facts
//! and blockers; how something is removed is one of the engine's own closed list
//! (`Method`), carried out and recorded by the engine (`remove`).
//!
//! What the engine holds a provider to, here and not in the provider's own code:
//! - Everything it finds is of a kind it declared. Anything else is shown and never removed.
//! - **Each kind declares its action** (`Action`): show it, remove it (to the Trash or by
//!   the vendor's own tool), stop it, or the worktree transaction. A kind declared `Show`
//!   hands out nothing removable, whatever its items say; that is what a new kind starts
//!   as, and moving it to removing is one line here, with the owner's word. A removal
//!   method outside the action's own is refused.
//! - **Each action has a floor of questions** (`Action::floor`) that must be answered
//!   before anything is removed. The engine answers some itself (`ENGINE_ASKS`); the kind
//!   declares the rest in `asks`, and may add, never take away. A test holds every kind to
//!   its floor; the evidence set of every item is built from the same declaration.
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

/// What may be done with the items of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Shown, never removed.
    Show,
    /// Moved to the Trash.
    Trash,
    /// Removed by the tool that installed it (`simctl`, `rustup`).
    Vendor,
    /// A process, asked to end.
    Stop,
    /// The engine's own transaction for a worktree.
    Worktree,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Show => "show",
            Action::Trash => "trash",
            Action::Vendor => "vendor",
            Action::Stop => "stop",
            Action::Worktree => "worktree",
        }
    }

    /// The questions every item of this action answers before it may go.
    pub fn floor(self) -> &'static [&'static str] {
        match self {
            Action::Show => &[],
            Action::Trash | Action::Vendor => &["use", "recent", "keep", "claims", "worth"],
            Action::Stop => &["use", "recent", "keep", "claims"],
            Action::Worktree => crate::evidence::QUESTIONS,
        }
    }

    /// The removal methods of the engine's closed list this action may use.
    pub fn methods(self) -> &'static [Method] {
        match self {
            Action::Show | Action::Worktree => &[],
            Action::Trash => &[Method::Trash],
            Action::Vendor => &[Method::SimctlDelete, Method::SimctlRuntimeDelete, Method::RustupUninstall],
            Action::Stop => &[Method::Terminate, Method::SimctlShutdown],
        }
    }
}

/// The questions the engine answers itself for every item that has a place on disk:
/// a program with a file open in it, the user's "always keep", a claim, what it frees.
#[cfg_attr(not(test), allow(dead_code))] // Held by the floor test; the engine asks them in `evidence`.
pub const ENGINE_ASKS: &[&str] = &["use", "keep", "claims", "worth"];

/// A kind of item, as its provider declares it.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub id: &'static str,
    pub action: Action,
    /// What the provider itself asks of each item, beyond what the engine asks.
    pub asks: &'static [&'static str],
}

impl Kind {
    /// Every question an item of this kind answers, in the order they are shown.
    pub fn questions(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = self.action.floor().to_vec();
        for q in self.asks {
            if !v.contains(q) {
                v.push(q);
            }
        }
        v
    }
}

pub const fn show(id: &'static str) -> Kind {
    Kind { id, action: Action::Show, asks: &[] }
}
pub const fn trash(id: &'static str, asks: &'static [&'static str]) -> Kind {
    Kind { id, action: Action::Trash, asks }
}
pub const fn vendor(id: &'static str, asks: &'static [&'static str]) -> Kind {
    Kind { id, action: Action::Vendor, asks }
}

pub struct Provider {
    pub id: &'static str,
    /// Every kind of item it may find, with what may be done with it.
    pub kinds: &'static [Kind],
    /// What it reads of others' results: `worktrees`, or another provider's id.
    pub needs: &'static [&'static str],
    /// The part of the scan the user can turn off.
    pub on: fn(&Config) -> bool,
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
const STOP: &[&str] = &["use", "recent", "made_by"];
pub const BUILT_IN: &[Kind] = &[
    Kind { id: "worktree", action: Action::Worktree, asks: &[] },
    Kind { id: "proc-emulator", action: Action::Stop, asks: STOP },
    Kind { id: "proc-simulator", action: Action::Stop, asks: STOP },
    Kind { id: "proc-dev", action: Action::Stop, asks: STOP },
    Kind { id: "proc-mcp", action: Action::Stop, asks: STOP },
    Kind { id: "proc-shell", action: Action::Stop, asks: STOP },
    Kind { id: "proc-session", action: Action::Stop, asks: STOP },
];

pub fn of_kind(kind: &str) -> Option<&'static Provider> {
    ALL.iter().copied().find(|p| p.kinds.iter().any(|k| k.id == kind))
}

/// The declaration of a kind, whoever finds it.
pub fn kind(id: &str) -> Option<&'static Kind> {
    ALL.iter().flat_map(|p| p.kinds.iter()).chain(BUILT_IN.iter()).find(|k| k.id == id)
}

/// What the engine lets through of what a provider found.
pub fn admit(p: &Provider, found: &mut Found) {
    for (it, _) in found.iter_mut() {
        admit_one(p, it);
    }
}

pub fn admit_one(p: &Provider, it: &mut Item) {
    let declared = p.kinds.iter().find(|k| k.id == it.kind);
    debug_assert!(declared.is_some(), "{} found a {}, which it didn't declare", p.id, it.kind);
    let allowed = declared.is_some_and(|k| k.action.methods().contains(&it.method));
    debug_assert!(allowed || it.method == Method::None || declared.is_none_or(|k| k.action == Action::Show),
        "{} removes a {} by {}, which its action doesn't allow", p.id, it.kind, it.method.as_str());
    if !allowed {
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
    let _look = crate::hosts::one_look();
    let mut it = (p.find)(cfg, old)?;
    admit_one(p, &mut it);
    // The engine's own question, asked again now: a program with a file open in it.
    let open = if cfg.check_processes { crate::hosts::open_files() } else { Ok(vec![]) };
    crate::evidence::judge_item(cfg, &mut it, &open);
    Some(it)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_one_provider_and_every_provider_kind_is_explained() {
        for (kind, _) in crate::items::KINDS {
            let n = ALL.iter().filter(|p| p.kinds.iter().any(|k| k.id == *kind)).count();
            assert_eq!(n, usize::from(!BUILT_IN.iter().any(|k| k.id == *kind)), "{kind}");
        }
        for p in ALL {
            for k in p.kinds {
                assert!(crate::items::KINDS.iter().any(|x| x.0 == k.id), "{} declares {}, which nothing explains", p.id, k.id);
            }
        }
        for k in BUILT_IN {
            assert!(crate::items::KINDS.iter().any(|x| x.0 == k.id), "{} is built in, and nothing explains it", k.id);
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

    /// Every kind that may be removed answers every question of its action's floor: the
    /// engine answers its own, and the kind declares the rest.
    #[test]
    fn every_kind_answers_the_floor_of_its_action() {
        for k in ALL.iter().flat_map(|p| p.kinds.iter()).chain(BUILT_IN.iter()) {
            if k.action == Action::Worktree {
                continue;
            }
            for q in k.action.floor() {
                assert!(ENGINE_ASKS.contains(q) || k.asks.contains(q), "{} is a {} kind and doesn't ask {q}", k.id, k.action.as_str());
            }
            for q in k.asks {
                assert!(crate::evidence::ITEM_QUESTIONS.contains(q), "{} asks {q}, which isn't a question", k.id);
            }
            assert!(k.action != Action::Show || k.asks.is_empty(), "{} is only shown and asks nothing", k.id);
        }
    }

    /// A method outside the action's own is refused, and so is any method of a kind only shown.
    #[test]
    fn an_action_allows_its_own_methods_only() {
        assert!(Action::Show.methods().is_empty());
        assert_eq!(Action::Trash.methods(), &[Method::Trash]);
        assert!(!Action::Vendor.methods().contains(&Method::Trash));
        assert!(!Action::Stop.methods().contains(&Method::Trash));
    }

    /// The default for a new provider, held by the engine: whatever it says of its items,
    /// none of them can be removed.
    #[test]
    fn a_provider_that_only_shows_can_hand_out_nothing_removable() {
        fn none(_: &mut Look) -> Found {
            vec![]
        }
        const SHOWS: &[Kind] = &[show("cache")];
        const REMOVES: &[Kind] = &[trash("cache", &["recent"])];
        let shows = Provider { id: "new", kinds: SHOWS, needs: &[], on: |_| true, discover: none, find: |_, _| None };
        let mut it = Item { kind: "cache".into(), method: Method::Trash, removable: true, ..Default::default() };
        admit_one(&shows, &mut it);
        assert!(!it.removable && it.method == Method::None);

        let removes = Provider { kinds: REMOVES, ..shows };
        let mut it = Item { kind: "cache".into(), method: Method::Trash, ..Default::default() };
        admit_one(&removes, &mut it);
        assert!(it.removable);
        let mut kept = Item { kind: "cache".into(), method: Method::Trash, blockers: vec![crate::model::Fact::new("recent", &[])], ..Default::default() };
        admit_one(&removes, &mut kept);
        assert!(!kept.removable, "a blocker stays a blocker");
    }
}
