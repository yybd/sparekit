//! Resource providers: one for each family of things that take disk space.
//!
//! A provider finds things and says what is true of each one. **It removes nothing and
//! decides nothing the engine doesn't check.** What it hands back is a `Resource` with facts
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
//! - **Before anything is removed, its questions are answered.** The engine asks its own
//!   of everything it may remove (`ENGINE_ASKS`); the kind declares the rest in `asks`,
//!   and the facts that answer each in its provider's `answers`. The evidence set of every
//!   item is built from that, and judged by the engine (`evidence`).
//! - It runs after the providers it `needs`, and only when its part of the scan is on.
//! - The passes that follow every provider are the engine's: the user's "always keep", a
//!   claim from outside, sizes, and what removing really frees (`scan`).
//!
//! `docs/providers.md` has the interface on paper, against the two hard cases.

use crate::config::Config;
use crate::model::{Resource, Method, Source, Worktree};
use std::path::PathBuf;

/// What a provider found: each item, and the folder to measure for its size.
pub type Found = Vec<(Resource, Option<PathBuf>)>;

/// What a provider is given to look with, and where it says what it looked at.
pub struct Look<'a> {
    pub cfg: &'a Config,
    pub now: u64,
    /// The worktrees as their provider judged them, for a provider that `needs` them.
    pub worktrees: Vec<Worktree>,
    /// What the engine knows of the machine for this scan: running programs, sessions,
    /// claims. Read once; a provider that looks alone (`find`) reads its own.
    pub ctx: Option<&'a crate::classify::Ctx<'a>>,
    /// Sizes measured by an earlier scan, still good.
    pub known: Option<&'a crate::size::Known>,
    /// Worktree records whose folders are gone.
    pub prunable: usize,
    /// What was looked at, for the scan's list of sources.
    pub sources: Vec<Source>,
    pub notes: Vec<String>,
    /// The list of processes, when a provider read it: an error there is said once.
    pub procs: Result<Vec<(i32, String)>, String>,
    /// What the processes provider looked at, and the machine's memory.
    pub processes: crate::model::ProcScope,
}

impl<'a> Look<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self {
            cfg,
            now: crate::util::now_secs(),
            worktrees: Vec::new(),
            ctx: None,
            known: None,
            prunable: 0,
            sources: Vec::new(),
            notes: Vec::new(),
            procs: Ok(vec![]),
            processes: Default::default(),
        }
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

    /// The removal methods of the engine's closed list this action may use.
    pub fn methods(self) -> &'static [Method] {
        match self {
            Action::Show => &[],
            Action::Worktree => &[Method::Worktree],
            Action::Trash => &[Method::Trash],
            Action::Vendor => &[Method::SimctlDelete, Method::SimctlRuntimeDelete, Method::RustupUninstall],
            Action::Stop => &[Method::Terminate, Method::SimctlShutdown],
        }
    }
}

/// The questions the engine answers itself for every item that has a place on disk:
/// a program with a file open in it, the user's "always keep", a claim, what it frees.
impl Action {
    /// The engine's own questions of an item of this action. A process has no files to be
    /// open, claimed or freed: of it the engine asks only the user's "always keep".
    pub fn engine_asks(self) -> &'static [&'static str] {
        match self {
            Action::Show => &[],
            Action::Worktree => &["processes", "claims", "keep"],
            Action::Trash | Action::Vendor => ENGINE_ASKS,
            Action::Stop => &["keep"],
        }
    }
}

pub const ENGINE_ASKS: &[&str] = &["use", "keep", "claims", "worth"];

/// The facts the engine answers its own questions with, for every provider.
pub const ENGINE_ANSWERS: &[(&str, &[&str])] = &[
    ("use", &["files_open", "open_unknown", "reach_kept", "reach_unknown"]),
    ("keep", &["kept_by_you", "not_here"]),
    ("claims", &["claimed", "unread_claim"]),
    ("worth", &["frees_little", "frees_nothing", "other_disk", "no_trash"]),
];

/// The question a fact about an item of `kind` answers: its provider's word, then the
/// engine's. None when neither declared it.
pub fn answers(kind: &str, code: &str) -> Option<&'static str> {
    let find = |t: &'static [(&'static str, &'static [&'static str])]| t.iter().find(|(_, cs)| cs.contains(&code)).map(|(q, _)| *q);
    of_kind(kind).and_then(|p| find(p.answers)).or_else(|| find(ENGINE_ANSWERS))
}

/// A kind of item, as its provider declares it.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub id: &'static str,
    /// What one is called, in English: the page's words are `kind_` and the id.
    pub name: &'static str,
    pub action: Action,
    /// What the provider itself asks of each item, beyond what the engine asks.
    pub asks: &'static [&'static str],
}

impl Kind {
    /// Every question an item of this kind answers, in the order they are shown.
    pub fn questions(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = self.action.engine_asks().to_vec();
        for q in self.asks {
            if !v.contains(q) {
                v.push(q);
            }
        }
        v
    }
}

pub const fn show(id: &'static str, name: &'static str) -> Kind {
    Kind { id, name, action: Action::Show, asks: &[] }
}
pub const fn trash(id: &'static str, name: &'static str, asks: &'static [&'static str]) -> Kind {
    Kind { id, name, action: Action::Trash, asks }
}
pub const fn vendor(id: &'static str, name: &'static str, asks: &'static [&'static str]) -> Kind {
    Kind { id, name, action: Action::Vendor, asks }
}
pub const fn stop(id: &'static str, name: &'static str) -> Kind {
    Kind { id, name, action: Action::Stop, asks: STOP }
}

pub struct Provider {
    pub id: &'static str,
    /// Every kind of item it may find, with what may be done with it.
    pub kinds: &'static [Kind],
    /// What its facts say in English, by code: `{name}` is the value of that name. The page
    /// words them in every language from `lang/*.json`, by `f_` and the code.
    pub words: &'static [(&'static str, &'static str)],
    /// For each question it asks, every fact it may answer it with. The evidence set is built
    /// from this, and an item with a fact its provider didn't declare stops a test build.
    pub answers: &'static [(&'static str, &'static [&'static str])],
    /// What it reads of others' results: `worktrees`, or another provider's id.
    pub needs: &'static [&'static str],
    /// The part of the scan the user can turn off.
    pub on: fn(&Config) -> bool,
    pub discover: fn(&mut Look) -> Found,
    /// One item as it is now, for the recheck before a removal. None when it is gone.
    pub find: fn(&Config, &Resource) -> Option<Resource>,
}

/// Every provider, in the order they run: one that needs another comes after it.
pub const ALL: &[&Provider] = &[
    &crate::worktrees::PROVIDER,
    &crate::caches::PROVIDER,
    &crate::ai::PROVIDER,
    &crate::agent_temp::PROVIDER,
    &crate::items::DEVICES,
    &crate::worktree_builds::PROVIDER,
    &crate::procs::PROVIDER,
];

/// What every process is asked before it is stopped.
pub const STOP: &[&str] = &["use", "recent", "made_by"];

/// A booted simulator: who booted it no source tells, so that isn't asked; whether anyone
/// still needs it is, through who holds it now (the owner's word, 20.12.2026).
pub const SIMULATOR: &[&str] = &["use", "recent"];

/// A kind stopped with only these questions.
pub const fn stop_asking(id: &'static str, name: &'static str, asks: &'static [&'static str]) -> Kind {
    Kind { id, name, action: Action::Stop, asks }
}

/// Every provider.
pub fn every() -> impl Iterator<Item = &'static Provider> {
    ALL.iter().copied()
}

pub fn of_kind(kind: &str) -> Option<&'static Provider> {
    every().find(|p| p.kinds.iter().any(|k| k.id == kind))
}

/// A fact in the words of the provider that says it, if one does.
pub fn words(f: &crate::model::Fact) -> Option<String> {
    let (_, t) = ALL.iter().flat_map(|p| p.words.iter()).find(|(c, _)| *c == f.code)?;
    // Each `{name}` is the value of that name, and a value the fact doesn't carry is empty.
    let mut s = String::new();
    let mut rest = *t;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { break };
        s.push_str(&rest[..i]);
        s.push_str(f.args.get(&rest[i + 1..i + j]).map(String::as_str).unwrap_or(""));
        rest = &rest[i + j + 1..];
    }
    s.push_str(rest);
    Some(s)
}

/// Every kind there is, whoever finds it.
pub fn kinds() -> impl Iterator<Item = &'static Kind> {
    every().flat_map(|p| p.kinds.iter())
}

/// The declaration of a kind, whoever finds it.
pub fn kind(id: &str) -> Option<&'static Kind> {
    kinds().find(|k| k.id == id)
}

/// What the engine lets through of what a provider found.
pub fn admit(p: &Provider, found: &mut Found) {
    for (it, _) in found.iter_mut() {
        admit_one(p, it);
    }
}

pub fn admit_one(p: &Provider, it: &mut Resource) {
    let declared = p.kinds.iter().find(|k| k.id == it.kind);
    debug_assert!(declared.is_some(), "{} found a {}, which it didn't declare", p.id, it.kind);
    let allowed = declared.is_some_and(|k| k.action.methods().contains(&it.method));
    debug_assert!(allowed || it.method == Method::None || declared.is_none_or(|k| k.action == Action::Show),
        "{} removes a {} by {}, which its action doesn't allow", p.id, it.kind, it.method.as_str());
    if !allowed {
        it.method = Method::None;
    }
    // The thing itself, not only what it holds: a folder made again at the same path is
    // another resource. A worktree's own classification adds it.
    if it.kind != "worktree" {
        if let Some(id) = it.path.as_deref().map(crate::platform::identity).filter(|i| !i.is_empty()) {
            it.fingerprint = format!("{}|{id}", it.fingerprint);
        }
    }
    let may = it.blockers.is_empty() && it.method != Method::None;
    // A worktree comes judged by its provider, with more than its blockers: the engine only
    // tightens that.
    it.removable = if it.kind == "worktree" { it.removable && may } else { may };
}

/// Everything every provider that is on finds.
pub fn discover_all(look: &mut Look) -> Found {
    let mut found = Found::new();
    let mut ran = vec![];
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
pub fn find(cfg: &Config, old: &Resource) -> Option<Resource> {
    let p = of_kind(&old.kind)?;
    let _look = crate::hosts::one_look();
    let mut it = (p.find)(cfg, old)?;
    admit_one(p, &mut it);
    // Whether it frees enough was answered by the scan that offered it; what it frees is
    // measured again as it goes.
    if old.removable {
        it.looked_at(&["worth"]);
    }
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
        let mut ids: Vec<&str> = kinds().map(|k| k.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "a kind is declared twice");
        for k in kinds() {
            assert!(!k.name.is_empty(), "{} has no name", k.id);
        }
        // Two providers saying the same code would say it two ways.
        let mut codes: Vec<&str> = ALL.iter().flat_map(|p| p.words.iter().map(|w| w.0)).collect();
        let n = codes.len();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), n, "a fact is worded by two providers");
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

    /// Every question a kind asks is one there is, and a kind only shown asks nothing.
    #[test]
    fn every_kind_asks_questions_there_are_and_each_has_its_answers() {
        for k in kinds() {
            let there_are = if k.action == Action::Worktree { crate::evidence::QUESTIONS } else { crate::evidence::ITEM_QUESTIONS };
            for q in k.questions() {
                assert!(there_are.contains(&q), "{} asks {q}, which isn't a question", k.id);
            }
            assert!(k.action != Action::Show || k.asks.is_empty(), "{} is only shown and asks nothing", k.id);
        }
        // Every question a provider answers is one its kinds ask, or the engine's, or why a
        // kind is only shown; and every question a kind asks has an answer declared.
        for p in every() {
            for (q, codes) in p.answers {
                assert!(*q == "action" || p.kinds.iter().any(|k| k.questions().contains(q)), "{} answers {q}, which none of its kinds asks", p.id);
                assert!(!codes.is_empty(), "{} answers {q} with nothing", p.id);
            }
            for k in p.kinds {
                for q in k.asks {
                    assert!(p.answers.iter().any(|(a, _)| a == q), "{} asks {q} and declares no answer", k.id);
                }
            }
        }
    }

    #[test]
    fn a_fact_in_a_providers_words_takes_its_values() {
        let f = crate::model::Fact::new("avd_image", &[("image", "android-35".into())]);
        assert_eq!(words(&f).as_deref(), Some("boots from android-35"));
        let none = crate::model::Fact::new("avd_image", &[]);
        assert_eq!(words(&none).as_deref(), Some("boots from "));
        assert_eq!(words(&crate::model::Fact::new("nobody_says_this", &[])), None);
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
        const SHOWS: &[Kind] = &[show("cache", "cache")];
        const REMOVES: &[Kind] = &[trash("cache", "cache", &["recent"])];
        let shows = Provider { id: "new", kinds: SHOWS, words: &[], answers: &[], needs: &[], on: |_| true, discover: none, find: |_, _| None };
        let mut it = Resource { kind: "cache".into(), method: Method::Trash, removable: true, ..Default::default() };
        admit_one(&shows, &mut it);
        assert!(!it.removable && it.method == Method::None);

        let removes = Provider { kinds: REMOVES, ..shows };
        let mut it = Resource { kind: "cache".into(), method: Method::Trash, ..Default::default() };
        admit_one(&removes, &mut it);
        assert!(it.removable);
        let mut kept = Resource { kind: "cache".into(), method: Method::Trash, blockers: vec![crate::model::Fact::new("recent", &[])], ..Default::default() };
        admit_one(&removes, &mut kept);
        assert!(!kept.removable, "a blocker stays a blocker");
    }
}
