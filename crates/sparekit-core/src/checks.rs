//! Checks: code that looks at one thing and finds, for each resource it applies to, the
//! holdings there are, or says it couldn't look (docs/model.md, 4; docs/providers.md).
//!
//! **A check is one declaration** (`CheckDecl`): its name, whether it applies to every
//! resource or to the kinds that choose it, the question it is shown under, every holding it
//! can find with its type, and its one implementation. `ALL` lists every check; a kind
//! chooses its own by name (`provider::Kind::checks`).
//!
//! **Where a check looks.** A check on every resource that needs only the resource and what
//! the core read (`Facts`) is looked at by the core (`Look::Core`). A check that needs what
//! a provider read while finding the resource (its git status, its walk of the files) is
//! looked at there and recorded on the resource (`Look::Recorded`): the provider says it
//! looked (`Resource::looked_at`) and adds what it found. A worktree's checks are looked at
//! by its own evidence set (`Look::Worktree`, in `evidence::of`). Either way the core reads
//! one answer for each check, and only the declaration says which holdings it may give.

use crate::config::Config;
use crate::hosts::CwdProc;
use crate::model::{Fact, Resource};
use crate::provider::{Action, Kind};

/// What a holding means, which decides how it is shown and what the scan answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Something uses it, now, lately or by name: protected.
    Use,
    /// It holds something that would be lost: protected.
    Value,
    /// Something it needs couldn't be looked at: missing.
    Unknown,
    /// Nothing uses it and nothing is unknown, but removing it isn't sparekit's call: review.
    Review,
}

/// Whom a check applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    /// Every resource, by its own rule only: no kind can refuse it.
    Every,
    /// The kinds that name it in their `checks`.
    Chosen,
}

/// The one answer of a look, and no other.
#[derive(Clone, Debug, PartialEq)]
pub enum Looked {
    /// By the check's own rule only: a file open in it, for something with no place on disk.
    NotApplicable,
    /// It failed, was cut off, or saw only part of what could change the decision.
    CouldntLook(Vec<Fact>),
    /// It looked, and found these holdings: none when the list is empty.
    Found(Vec<Fact>),
}

/// What the core read for this scan, for the checks it looks at itself.
pub struct Facts<'a> {
    pub cfg: &'a Config,
    /// Every file open on the machine, and every process's working folder.
    pub open: &'a Result<Vec<CwdProc>, String>,
    /// The claim files. None when a resource is looked at again on its own, before it is
    /// removed: the claims were answered by the scan, and the removal reads them itself.
    pub claims: Option<&'a crate::claims::Claims>,
}

/// Where a check's one implementation runs.
#[derive(Clone, Copy)]
pub enum Look {
    /// The core looks, from the resource and `Facts`.
    Core(fn(&Resource, &Facts) -> Looked),
    /// The provider looks while it finds the resource, and records the answer on it.
    Recorded,
    /// A worktree's evidence set looks (`evidence::of`).
    Worktree,
}

pub struct CheckDecl {
    pub id: &'static str,
    pub applies: Applies,
    /// The question it is shown under: several checks may answer one.
    pub question: &'static str,
    /// Every holding it can find, with its type.
    pub finds: &'static [(&'static str, Type)],
    pub look: Look,
}

impl CheckDecl {
    /// The type of `code`, if this check can find it.
    pub fn finds(&self, code: &str) -> Option<Type> {
        self.finds.iter().find(|(c, _)| *c == code).map(|(_, t)| *t)
    }

    /// Whether it applies to a resource of `kind`: always for one its kind chose; for one on
    /// every resource, by its own rule, which reads the kind's action and nothing else.
    pub fn applies_to(&self, kind: &Kind) -> bool {
        let a = kind.action;
        let removed = matches!(a, Action::Trash | Action::Vendor);
        match self.applies {
            Applies::Chosen => kind.checks.contains(&self.id),
            Applies::Every => match self.id {
                // A process has no files to be open, claimed or freed.
                "open" | "inside" | "claims" | "worth" => removed,
                "keep" => removed || a == Action::Stop,
                "here" => removed || a == Action::Stop,
                // A kind the user turned off: every kind, the worktree too.
                "off" => true,
                // Why a kind is only shown.
                "report_only" => a == Action::Show,
                _ => a != Action::Show && a != Action::Worktree,
            },
        }
    }
}

// ---------- the checks on every resource the core looks at ----------

fn held_on(r: &Resource, question: &str) -> bool {
    r.holdings.iter().any(|b| crate::evidence::item_question(&r.kind, b) == question)
}

/// A program with a file open in it. Asked of everything its kind lets go, after the
/// provider's look; something already in use there isn't looked at again.
fn open(r: &Resource, f: &Facts) -> Looked {
    let removing = crate::provider::kind(&r.kind).is_some_and(|k| k.action != Action::Show);
    let Some(p) = r.path.as_deref().filter(|_| removing && r.method != crate::model::Method::None) else {
        return Looked::NotApplicable;
    };
    if held_on(r, "use") {
        return Looked::Found(vec![]);
    }
    match f.open {
        Ok(list) => Looked::Found(crate::hosts::using(list, p).map(|x| Fact::new("files_open", &[("command", x.command.clone()), ("pid", x.pid.to_string())])).into_iter().collect()),
        // Said only when nothing else already keeps it.
        Err(_) if r.holdings.is_empty() => Looked::CouldntLook(vec![Fact::new("open_unknown", &[])]),
        Err(_) => Looked::CouldntLook(vec![]),
    }
}

/// A claim from a tool sparekit doesn't know, on it or on a folder it is in.
fn claims(r: &Resource, f: &Facts) -> Looked {
    match f.claims.and_then(|c| c.on_item(r)) {
        Some(x) if x.code == "unread_claim" => Looked::CouldntLook(vec![x]),
        x => Looked::Found(x.into_iter().collect()),
    }
}

/// The user's own "always keep".
fn keep(r: &Resource, f: &Facts) -> Looked {
    Looked::Found(crate::settings::kept_item(f.cfg, r).map(|k| Fact::new("kept_by_you", &[("path", crate::util::tilde(k))])).into_iter().collect())
}

/// Measured, and all or nearly all of it is shared with files that stay: removing it costs a
/// rebuild or an install and gives back next to nothing. Asked only of what nothing else
/// keeps.
fn worth(r: &Resource, f: &Facts) -> Looked {
    let (true, Some(frees), Some(size)) = (r.removable, r.frees_bytes, r.size_bytes) else { return Looked::Found(vec![]) };
    Looked::Found(if frees == 0 && size > 0 {
        vec![Fact::new("frees_nothing", &[])]
    } else if frees < size / 20 && frees < f.cfg.min_build_bytes {
        vec![Fact::new("frees_little", &[("bytes", crate::util::human(frees))])]
    } else {
        vec![]
    })
}

/// What this system can't carry out is shown, and stays: a question for a person, not
/// something that wasn't looked at (`Config::can`). Whether the Trash is on the same disk the
/// kind's provider says as it sets the method (`caches::trash`).
fn here(r: &Resource, f: &Facts) -> Looked {
    match f.cfg.can(&r.kind, r.method) {
        crate::platform::Can::No(why) if !r.holdings.iter().any(|x| x.code == why) => Looked::Found(vec![Fact::new(why, &[])]),
        _ => Looked::Found(vec![]),
    }
}

/// A check the core looks at, through its declaration.
pub fn ask(c: &CheckDecl, r: &Resource, f: &Facts) -> Looked {
    match c.look {
        Look::Core(look) => {
            let l = look(r, f);
            if let Looked::Found(x) | Looked::CouldntLook(x) = &l {
                debug_assert!(x.iter().all(|h| c.finds(&h.code).is_some()), "{} found what it doesn't declare: {x:?}", c.id);
            }
            l
        }
        // Looked at where the resource was found: what it recorded there is its answer.
        Look::Recorded | Look::Worktree => Looked::CouldntLook(vec![]),
    }
}

fn found(l: Looked) -> Vec<Fact> {
    match l {
        Looked::NotApplicable => vec![],
        Looked::CouldntLook(x) | Looked::Found(x) => x,
    }
}

/// A kind the user turned off: the user keeps it, as with "always keep". What reaches it is
/// kept by `inside`.
fn off(r: &Resource, f: &Facts) -> Looked {
    Looked::Found(if f.cfg.off(&r.kind) { vec![Fact::new("kind_off", &[("kind", r.kind.clone())])] } else { vec![] })
}

/// The core's checks on every resource, asked by the scan in this order once its provider
/// looked: what each finds is added, and anything found keeps it.
pub fn ask_every(it: &mut Resource, f: &Facts) {
    let applies = |c: &CheckDecl| crate::provider::kind(&it.kind).is_some_and(|k| c.applies_to(k));
    for x in found(ask(&OPEN, it, f)) {
        it.holdings.push(x);
    }
    it.removable &= it.holdings.is_empty();
    // What the user and other tools say comes first: it is the reason given.
    for x in found(ask(&CLAIMS, it, f)).into_iter().chain(found(ask(&KEEP, it, f))) {
        it.holdings.insert(0, x);
        it.removable = false;
    }
    if applies(&WORTH) && it.removable && it.frees_bytes.is_some() && it.size_bytes.is_some() {
        it.holdings.extend(found(ask(&WORTH, it, f)));
        it.removable = it.holdings.is_empty();
    }
}

/// The core's checks on a resource looked at again on its own, before it is removed.
pub fn ask_again(it: &mut Resource, f: &Facts) {
    it.holdings.extend(found(ask(&OPEN, it, f)));
    it.removable &= it.holdings.is_empty();
}

/// Whether the user turned its kind off, asked as the evidence is settled: at the scan and
/// again right before acting.
pub fn ask_off(it: &mut Resource, f: &Facts) {
    if it.holdings.iter().any(|h| h.code == "kind_off") {
        return;
    }
    let x = found(ask(&OFF, it, f));
    if !x.is_empty() {
        for h in x {
            it.holdings.insert(0, h);
        }
        it.removable = false;
    }
}

/// Whether the kind can be carried out here, asked as the evidence is settled.
pub fn ask_here(it: &mut Resource, f: &Facts) {
    let x = found(ask(&HERE, it, f));
    if !x.is_empty() {
        it.holdings.extend(x);
        it.removable = false;
    }
}

// ---------- recent use, written once for every kind that chooses it ----------

/// The look of `recent`, and of the worktree build folder's, with the parameters of the kind that chose it: its last use,
/// its limit in days, and the code it says recent use with. Its provider asks it while
/// finding the resource, from the last use it read.
pub(crate) fn recent(now: u64, last: Option<u64>, limit: u32, code: &str) -> Option<Fact> {
    debug_assert!(RECENT.finds(code).or(TREE_BUILD_RECENT.finds(code)).is_some(), "recent use said as {code}");
    if limit == 0 {
        return None;
    }
    // Not knowing when it was used is not knowing that nobody uses it.
    let Some(last) = last else { return Some(Fact::new("age_unknown", &[])) };
    let d = now.saturating_sub(last) / 86_400;
    (d < limit as u64).then(|| Fact::new(code, &[("days", d.to_string()), ("limit", limit.to_string())]))
}

// ---------- the declarations ----------

/// A program with a file open in it, or working in it.
pub const OPEN: CheckDecl = CheckDecl {
    id: "open",
    applies: Applies::Every,
    question: "use",
    finds: &[("files_open", Type::Use), ("open_unknown", Type::Unknown)],
    look: Look::Core(open),
};

/// A resource inside it that is kept, which removing it would take along. Gathered by the scan, across resources.
pub const INSIDE: CheckDecl = CheckDecl {
    id: "inside",
    applies: Applies::Every,
    question: "use",
    finds: &[("reach_kept", Type::Value), ("reach_unknown", Type::Unknown), ("reach_off", Type::Use)],
    look: Look::Recorded,
};

/// The user's own "always keep".
pub const KEEP: CheckDecl = CheckDecl {
    id: "keep",
    applies: Applies::Every,
    question: "keep",
    finds: &[("kept_by_you", Type::Use)],
    look: Look::Core(keep),
};

/// What other programs claim through claim files.
pub const CLAIMS: CheckDecl = CheckDecl {
    id: "claims",
    applies: Applies::Every,
    question: "claims",
    finds: &[("claimed", Type::Use), ("unread_claim", Type::Unknown)],
    look: Look::Core(claims),
};

/// Whether this system can carry out the kind's method here.
pub const HERE: CheckDecl = CheckDecl {
    id: "here",
    applies: Applies::Every,
    question: "action",
    finds: &[("not_here", Type::Review), ("no_trash", Type::Review)],
    look: Look::Core(here),
};

/// Whether removing it frees enough.
pub const WORTH: CheckDecl = CheckDecl {
    id: "worth",
    applies: Applies::Every,
    question: "worth",
    finds: &[("frees_little", Type::Review), ("frees_nothing", Type::Review), ("other_disk", Type::Review)],
    look: Look::Core(worth),
};

/// Why a kind that is only shown isn't removed: its own tool cleans it, or it isn't sparekit's call.
pub const REPORT_ONLY: CheckDecl = CheckDecl {
    id: "report_only",
    applies: Applies::Every,
    question: "action",
    finds: &[("archive_report_only", Type::Review), ("backup_report_only", Type::Review), ("cache_report_only", Type::Review), ("python_report_only", Type::Review), ("ai_report_only", Type::Review), ("vm_computer_report_only", Type::Review), ("vm_report_only", Type::Review)],
    look: Look::Recorded,
};

/// Recent use: the last time it was used, against the kind's limit in days.
pub const RECENT: CheckDecl = CheckDecl {
    id: "recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("recent", Type::Use), ("repo_recent", Type::Use), ("installed_recent", Type::Use), ("model_recent", Type::Use), ("age_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// The newest change in a scratch folder.
pub const TEMP_RECENT: CheckDecl = CheckDecl {
    id: "temp_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("recent", Type::Use), ("temp_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Recent work in the worktree a build folder belongs to.
pub const TREE_BUILD_RECENT: CheckDecl = CheckDecl {
    id: "tree_build_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("age_unknown", Type::Unknown), ("recent", Type::Use), ("wt_activity_unknown", Type::Unknown), ("wt_recent", Type::Use), ("wt_session_recent", Type::Use)],
    look: Look::Recorded,
};

/// How long a process, a session or a simulator has run or been used.
pub const PROC_RECENT: CheckDecl = CheckDecl {
    id: "proc_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("proc_age_unknown", Type::Unknown), ("proc_young", Type::Use), ("session_recent", Type::Review), ("sim_use_unknown", Type::Unknown), ("sim_used_recent", Type::Use)],
    look: Look::Recorded,
};

/// A process working inside it, or in the project it belongs to.
pub const PROC_INSIDE: CheckDecl = CheckDecl {
    id: "proc_inside",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("procs_in_repo", Type::Use), ("procs_unknown_repo", Type::Unknown), ("temp_in_use", Type::Use), ("wt_in_use", Type::Use), ("wt_in_use_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// A program with the model open.
pub const MODEL_OPEN: CheckDecl = CheckDecl {
    id: "model_open",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("model_open", Type::Use)],
    look: Look::Recorded,
};

/// A device or emulator running.
pub const DEVICE_RUNNING: CheckDecl = CheckDecl {
    id: "device_running",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("booted", Type::Use), ("devices_booted", Type::Use), ("emulator_running", Type::Use), ("procs_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Whether anyone needs a process now: a window, a terminal, a connection, its processor time, what runs under it.
pub const PROC_USE: CheckDecl = CheckDecl {
    id: "proc_use",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("proc_agent_inside", Type::Use), ("proc_busy", Type::Use), ("proc_connected", Type::Use), ("proc_net_unknown", Type::Unknown), ("proc_self", Type::Use), ("proc_tests", Type::Use), ("proc_tty", Type::Use), ("proc_window", Type::Use), ("session_busy", Type::Review), ("sim_held", Type::Use), ("session_role_unknown", Type::Unknown), ("session_running", Type::Review), ("session_share_unknown", Type::Unknown), ("session_shared", Type::Review)],
    look: Look::Recorded,
};

/// Something that needs a tool or a version: a project naming it, the default, the newest of its line.
pub const NEEDED: CheckDecl = CheckDecl {
    id: "needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("ndk_unclear", Type::Unknown), ("newest_support", Type::Use), ("no_rustup", Type::Unknown), ("playwright_unclear", Type::Unknown), ("playwright_used", Type::Use), ("rust_default", Type::Use), ("rust_no_default", Type::Unknown), ("sdk_unclear", Type::Unknown), ("version_default", Type::Use), ("version_globals", Type::Review), ("version_newest", Type::Use), ("version_unclear", Type::Unknown), ("version_used", Type::Use)],
    look: Look::Recorded,
};

/// Something that needs a device or a system image.
pub const DEVICE_NEEDED: CheckDecl = CheckDecl {
    id: "device_needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("device_yours", Type::Review), ("devices_with_apps", Type::Use), ("not_deletable", Type::Review), ("used_by_avds", Type::Use), ("device_unread", Type::Unknown), ("devices_unread", Type::Unknown)],
    look: Look::Recorded,
};

/// Whether a model's files are laid out as its program reads them.
pub const MODEL_NEEDED: CheckDecl = CheckDecl {
    id: "model_needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("hf_layout", Type::Unknown), ("model_imported", Type::Review)],
    look: Look::Recorded,
};

/// Files in a build folder that no build makes again: a finished package, a tracked or unignored file, a repository inside.
pub const WORK: CheckDecl = CheckDecl {
    id: "work",
    applies: Applies::Chosen,
    question: "work",
    finds: &[("build_local_files", Type::Value), ("build_unread_unknown", Type::Unknown), ("nested_repo", Type::Review), ("not_ignored", Type::Review), ("release_files", Type::Value), ("release_files_unknown", Type::Unknown), ("tracked_files", Type::Review), ("wt_changes_stay", Type::Value), ("wt_locked", Type::Review), ("wt_session_stays", Type::Value)],
    look: Look::Recorded,
};

/// The session that made a scratch folder.
pub const TEMP_SESSION: CheckDecl = CheckDecl {
    id: "temp_session",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("temp_session_idle", Type::Use), ("temp_session_open", Type::Use), ("temp_sessions_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// The lists of sessions a worktree's build folder could be named in.
pub const TREE_SESSION: CheckDecl = CheckDecl {
    id: "tree_session",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("unread_chat", Type::Unknown), ("unread_desktop", Type::Unknown), ("unread_sessions", Type::Unknown), ("wt_session_unread", Type::Unknown)],
    look: Look::Recorded,
};

/// Who started a process, and whether it can come back.
pub const PROC_MADE_BY: CheckDecl = CheckDecl {
    id: "proc_made_by",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("proc_launchd_unknown", Type::Unknown), ("proc_parent", Type::Use), ("proc_server_yours", Type::Review), ("session_elsewhere", Type::Review), ("session_no_record", Type::Review), ("session_unsaved", Type::Review)],
    look: Look::Recorded,
};

/// Uncommitted changes in a worktree.
pub const TREE_CHANGES: CheckDecl = CheckDecl {
    id: "tree_changes",
    applies: Applies::Chosen,
    question: "changes",
    finds: &[("tree_dirty", Type::Review), ("tree_dirty_unknown", Type::Unknown)],
    look: Look::Worktree,
};

/// Programs working in a worktree.
pub const TREE_PROCESSES: CheckDecl = CheckDecl {
    id: "tree_processes",
    applies: Applies::Chosen,
    question: "processes",
    finds: &[("tree_proc", Type::Review), ("tree_proc_claude", Type::Review), ("tree_proc_desktop", Type::Review), ("tree_proc_open", Type::Review), ("tree_procs_unknown", Type::Unknown)],
    look: Look::Worktree,
};

/// Running Claude Code sessions.
pub const TREE_SESSIONS: CheckDecl = CheckDecl {
    id: "tree_sessions",
    applies: Applies::Chosen,
    question: "sessions",
    finds: &[("unread_sessions", Type::Unknown)],
    look: Look::Worktree,
};

/// Sessions of the Claude app.
pub const TREE_DESKTOP: CheckDecl = CheckDecl {
    id: "tree_desktop",
    applies: Applies::Chosen,
    question: "desktop",
    finds: &[("tree_held_desktop", Type::Review), ("tree_held_desktop_nodays", Type::Review), ("tree_quiet_desktop", Type::Review), ("unread_desktop", Type::Unknown), ("wt_session_unread", Type::Unknown)],
    look: Look::Worktree,
};

/// Conversations an agent has open in a worktree.
pub const TREE_CHAT: CheckDecl = CheckDecl {
    id: "tree_chat",
    applies: Applies::Chosen,
    question: "chat",
    finds: &[("tree_held_chat", Type::Review), ("tree_held_chat_nodays", Type::Review), ("tree_quiet_chat", Type::Review), ("unread_chat", Type::Unknown)],
    look: Look::Worktree,
};

/// Recent work in a worktree.
pub const TREE_RECENT: CheckDecl = CheckDecl {
    id: "tree_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("tree_held_recent", Type::Review)],
    look: Look::Worktree,
};

/// Commits on no branch, or a lock.
pub const TREE_GIT: CheckDecl = CheckDecl {
    id: "tree_git",
    applies: Applies::Chosen,
    question: "git",
    finds: &[("tree_detached", Type::Review), ("tree_locked", Type::Review), ("tree_locked_reason", Type::Review), ("tree_no_head", Type::Review)],
    look: Look::Worktree,
};

/// Files removing a worktree would lose.
pub const TREE_FILES: CheckDecl = CheckDecl {
    id: "tree_files",
    applies: Applies::Chosen,
    question: "files",
    finds: &[("tree_ignored", Type::Review), ("tree_release", Type::Review), ("tree_release_unknown", Type::Unknown), ("wt_build_unreadable", Type::Unknown), ("wt_ignored_unlisted", Type::Unknown), ("wt_nested_repo", Type::Review)],
    look: Look::Worktree,
};

/// A kind the user turned off, on a resource of it.
pub const OFF: CheckDecl = CheckDecl {
    id: "off",
    applies: Applies::Every,
    question: "keep",
    finds: &[("kind_off", Type::Use)],
    look: Look::Core(off),
};

/// Every check.
pub const ALL: &[&CheckDecl] = &[&OFF, &OPEN, &INSIDE, &KEEP, &CLAIMS, &HERE, &WORTH, &REPORT_ONLY, &RECENT, &TEMP_RECENT, &TREE_BUILD_RECENT, &PROC_RECENT, &PROC_INSIDE, &MODEL_OPEN, &DEVICE_RUNNING, &PROC_USE, &NEEDED, &DEVICE_NEEDED, &MODEL_NEEDED, &WORK, &TEMP_SESSION, &TREE_SESSION, &PROC_MADE_BY, &TREE_CHANGES, &TREE_PROCESSES, &TREE_SESSIONS, &TREE_DESKTOP, &TREE_CHAT, &TREE_RECENT, &TREE_GIT, &TREE_FILES];

/// Every check that applies to a resource of `kind`, on every resource first.
pub fn of(kind: &Kind) -> Vec<&'static CheckDecl> {
    let mut v: Vec<&'static CheckDecl> = ALL.iter().copied().filter(|c| c.applies == Applies::Every && c.applies_to(kind)).collect();
    v.extend(kind.checks.iter().filter_map(|id| by_id(id)));
    v
}

pub fn by_id(id: &str) -> Option<&'static CheckDecl> {
    ALL.iter().copied().find(|c| c.id == id)
}

/// The check that found `code` about a resource of `kind`: one its kind chose, then one on
/// every resource. None when no check that could apply declares it.
pub fn finder(kind: &str, code: &str) -> Option<&'static CheckDecl> {
    let chosen = crate::provider::kind(kind).map(|k| k.checks).unwrap_or(&[]);
    chosen
        .iter()
        .filter_map(|id| by_id(id))
        .find(|c| c.finds(code).is_some())
        .or_else(|| ALL.iter().copied().find(|c| c.applies == Applies::Every && c.finds(code).is_some()))
}

/// The type of a holding about a resource of `kind`, as the check that found it declares.
pub fn type_of(kind: &str, code: &str) -> Option<Type> {
    finder(kind, code).and_then(|c| c.finds(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held")
    }

    fn item(kind: &str, path: Option<&str>) -> Resource {
        Resource {
            kind: kind.into(),
            name: "x".into(),
            path: path.map(std::path::PathBuf::from),
            method: crate::model::Method::Trash,
            removable: true,
            ..Default::default()
        }
    }

    fn codes(l: &Looked) -> Vec<&str> {
        match l {
            Looked::NotApplicable => vec!["-"],
            Looked::CouldntLook(x) | Looked::Found(x) => x.iter().map(|f| f.code.as_str()).collect(),
        }
    }

    /// Every holding a look returns is in its `finds`, and each code has one check of a kind.
    #[test]
    fn every_check_declares_what_it_finds() {
        for k in crate::provider::kinds() {
            for c in of(k) {
                for (code, _) in c.finds {
                    let owners: Vec<&str> = of(k).iter().filter(|o| o.finds(code).is_some()).map(|o| o.id).collect();
                    assert_eq!(owners.len(), 1, "{} {code}: {owners:?}", k.id);
                }
            }
            for id in k.checks {
                assert!(by_id(id).is_some_and(|c| c.applies == Applies::Chosen), "{}: {id} isn't a check a kind chooses", k.id);
            }
        }
        let mut ids: Vec<&str> = ALL.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len(), "two checks with one name");
    }

    #[test]
    fn every_holding_has_its_words_in_ten_languages() {
        for c in ALL {
            for (code, _) in c.finds {
                for w in crate::words::all() {
                    assert!(w.page.contains_key(&format!("f_{code}")), "{}: f_{code}", w.lang);
                }
                assert!(!crate::items::fact_en(&Fact::new(code, &[])).is_empty(), "{code}");
            }
        }
    }

    /// No kind's declaration can leave out a check on every resource: it applies by the
    /// check's own rule, which reads only the kind's action.
    #[test]
    fn a_check_on_every_resource_cant_be_refused() {
        for k in crate::provider::kinds() {
            let mine = of(k);
            let refused = Kind { checks: &[], ..*k };
            let bare = of(&refused);
            for c in ALL.iter().filter(|c| c.applies == Applies::Every) {
                assert_eq!(mine.iter().any(|m| m.id == c.id), bare.iter().any(|m| m.id == c.id), "{} {}", k.id, c.id);
            }
        }
        // Every removable kind is asked every one of them but why a kind is only shown.
        let build = crate::provider::kind("build-dir").unwrap();
        let every: Vec<&str> = of(build).iter().filter(|c| c.applies == Applies::Every).map(|c| c.id).collect();
        assert_eq!(every, ["off", "open", "inside", "keep", "claims", "here", "worth"]);
    }

    /// "Doesn't apply" comes from the check's own rule, never from a missing answer.
    #[test]
    fn not_applicable_comes_only_from_the_checks_own_rule() {
        let c = cfg();
        // No place on disk: a file open in it doesn't apply.
        let f = Facts { cfg: &c, open: &Err("lsof failed".into()), claims: None };
        assert_eq!(open(&item("build-dir", None), &f), Looked::NotApplicable);
        // A place on disk and a failed read: couldn't look, never "doesn't apply".
        assert_eq!(codes(&open(&item("build-dir", Some("/nowhere/x")), &f)), ["open_unknown"]);
        assert!(matches!(open(&item("build-dir", Some("/nowhere/x")), &f), Looked::CouldntLook(_)));
        // No look of the core's answers "doesn't apply" for a resource with a place on disk.
        let ok = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        let r = item("build-dir", Some("/nowhere/x"));
        for look in [open as fn(&Resource, &Facts) -> Looked, claims, keep, worth, here, off] {
            assert_ne!(look(&r, &ok), Looked::NotApplicable);
        }
    }

    #[test]
    fn open_finds_a_program_in_it_and_none_where_there_is_none() {
        let c = cfg();
        let p = CwdProc { pid: 1, command: "cargo".into(), cwd: "/nowhere/x/debug".into(), fd: "3r".into() };
        let open_list = Ok(vec![p]);
        let f = Facts { cfg: &c, open: &open_list, claims: None };
        assert_eq!(codes(&open(&item("build-dir", Some("/nowhere/x")), &f)), ["files_open"]);
        assert!(codes(&open(&item("build-dir", Some("/nowhere/y")), &f)).is_empty());
    }

    #[test]
    fn keep_finds_what_the_user_keeps() {
        let mut c = cfg();
        c.keep = vec!["/nowhere/kept".into()];
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        assert_eq!(codes(&keep(&item("build-dir", Some("/nowhere/kept/target")), &f)), ["kept_by_you"]);
        assert!(codes(&keep(&item("build-dir", Some("/nowhere/other")), &f)).is_empty());
    }

    #[test]
    fn worth_finds_what_frees_little() {
        let c = cfg();
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        let sized = |size: u64, frees: u64| Resource { size_bytes: Some(size), frees_bytes: Some(frees), ..item("build-dir", Some("/x")) };
        assert_eq!(codes(&worth(&sized(1000, 0), &f)), ["frees_nothing"]);
        assert_eq!(codes(&worth(&sized(1000, 10), &f)), ["frees_little"]);
        assert!(codes(&worth(&sized(1000, 1000), &f)).is_empty());
    }

    #[test]
    fn here_finds_a_kind_not_tried_on_this_system() {
        let mut c = cfg();
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        assert!(codes(&here(&item("build-dir", Some("/x")), &f)).is_empty());
        c.only_kinds = vec!["node-version".into()];
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        assert_eq!(codes(&here(&item("build-dir", Some("/x")), &f)), ["not_here"]);
    }

    #[test]
    fn claims_finds_a_claim_and_a_claim_file_it_couldnt_read() {
        let t = tempfile::tempdir().unwrap();
        let c = Config::isolated(t.path().join("state"));
        let dir = t.path().join("state/claims");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.json"), r#"{"v":1,"by":"night-job","paths":["/work/repo"]}"#).unwrap();
        let cl = crate::claims::load(&c);
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: Some(&cl) };
        assert_eq!(codes(&claims(&item("build-dir", Some("/work/repo/target")), &f)), ["claimed"]);
        assert!(codes(&claims(&item("build-dir", Some("/elsewhere")), &f)).is_empty());
        std::fs::write(dir.join("b.json"), "{not json").unwrap();
        let cl = crate::claims::load(&c);
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: Some(&cl) };
        assert!(matches!(claims(&item("build-dir", Some("/elsewhere")), &f), Looked::CouldntLook(_)));
    }

    /// A holding's type is what the scan answers for it, for every kind that can find it.
    #[test]
    fn a_holdings_type_is_its_answer() {
        for k in crate::provider::kinds().filter(|k| k.action != Action::Worktree) {
            for c in of(k) {
                for (code, t) in c.finds {
                    let r = Resource { kind: k.id.into(), holdings: vec![Fact::new(code, &[])], ..Default::default() };
                    let want = match t {
                        Type::Use | Type::Value => "protected",
                        Type::Unknown => "missing",
                        Type::Review => "review",
                    };
                    assert_eq!(crate::outcome::of_item(&r), want, "{} {code}", k.id);
                }
            }
        }
    }
}
