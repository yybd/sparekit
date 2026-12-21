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

/// Reads: the machine's open files and every process's working folder, one list a scan.
/// Applies to: every resource its kind lets go (to the Trash, or by its vendor's tool). Not to one with
///   no place on disk or no method: there it doesn't apply. Asked after the provider looked, and not
///   again of something already in use; asked once more on its own right before removal. Providers that
///   read the list record its answer too (Xcode's folders, tool installs, build folders, models).
/// Finds: files_open, a use, naming the program and its pid.
/// Couldn't look: the list couldn't be read. That says open_unknown only when nothing else keeps the
///   resource. With process checks turned off the question is off, and keeps it too.
/// Tested by: src/checks.rs open_finds_a_program_in_it_and_none_where_there_is_none,
///   not_applicable_comes_only_from_the_checks_own_rule; tests/cases.rs a_file_open_in_a_resource_keeps_it;
///   tests/caches.rs a_repos_build_folder_with_a_file_in_use_is_kept;
///   src/evidence.rs an_item_whose_question_was_not_read_stays, a_check_turned_off_is_unknown
pub const OPEN: CheckDecl = CheckDecl {
    id: "open",
    applies: Applies::Every,
    question: "use",
    finds: &[("files_open", Type::Use), ("open_unknown", Type::Unknown)],
    look: Look::Core(open),
};

/// Reads: the scan's other resources with a place on disk, worktrees and items: which lie inside this
///   one, and whether each is kept, unknown, or of a kind the user turned off. Gathered by the scan
///   across resources, once every one is judged.
/// Applies to: every resource its kind lets go; the scan judges worktrees the same way.
/// Finds: reach_kept, a value: a resource inside it is kept, and removing this would take it along.
///   reach_off, a use: one inside is of a kind turned off; said even when something else keeps it, as
///   it is why that row isn't listed. The others are said only while nothing else keeps it.
/// Couldn't look: reach_unknown, when the one inside is kept by something that couldn't be looked at.
/// Tested by: src/scan.rs a_folder_with_a_kept_resource_inside_is_kept;
///   tests/cases.rs a_kind_that_is_off_inside_another_keeps_what_would_remove_it,
///   a_worktree_holding_a_build_folder_of_a_kind_that_is_off_is_kept_and_says_why
pub const INSIDE: CheckDecl = CheckDecl {
    id: "inside",
    applies: Applies::Every,
    question: "use",
    finds: &[("reach_kept", Type::Value), ("reach_unknown", Type::Unknown), ("reach_off", Type::Use)],
    look: Look::Recorded,
};

/// Reads: the user's own "always keep" list in the settings. A path of the resource, or one that goes
///   with it, is kept when it lies inside a kept path or holds one, as written or through links.
/// Applies to: every resource its kind lets go or stops. The worktree provider adds the same holding
///   itself, and so does the processes provider for an agent session, by its working folder.
/// Finds: kept_by_you, a use, put first: it is the reason given.
/// Couldn't look: none.
/// Tested by: src/checks.rs keep_finds_what_the_user_keeps;
///   tests/caches.rs always_keep_holds_through_links_and_for_a_path_inside_the_item;
///   tests/safety.rs a_path_the_user_always_keeps_is_never_offered;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered
pub const KEEP: CheckDecl = CheckDecl {
    id: "keep",
    applies: Applies::Every,
    question: "keep",
    finds: &[("kept_by_you", Type::Use)],
    look: Look::Core(keep),
};

/// Reads: the claim files (`*.json`) in the claims folder of sparekit's state folder, once a scan. Each
///   names a tool and whole paths, and may say until when; one past its time is ignored.
/// Applies to: every resource its kind lets go. The worktree provider asks the same claims itself, and
///   the processes provider for an agent session's working folder. Not asked of a resource looked at
///   again before removal: the removal reads the claims itself.
/// Finds: claimed, a use: a path of it is claimed, lies in a claimed folder, or holds one.
/// Couldn't look: unread_claim, when the folder can't be listed, or a claim file can't be read, is in a
///   newer format, names no tool or a path that isn't whole. It is given to every resource no claim names.
/// Tested by: src/checks.rs claims_finds_a_claim_and_a_claim_file_it_couldnt_read;
///   src/claims.rs a_claim_keeps_what_it_names_what_is_inside_it_and_what_holds_it,
///   a_claim_that_cant_be_read_keeps_everything, no_claims_folder_is_no_claims;
///   tests/worktrees.rs a_claim_from_outside_keeps_the_worktree_and_only_that_one,
///   a_claim_that_cant_be_read_keeps_every_worktree
pub const CLAIMS: CheckDecl = CheckDecl {
    id: "claims",
    applies: Applies::Every,
    question: "claims",
    finds: &[("claimed", Type::Use), ("unread_claim", Type::Unknown)],
    look: Look::Core(claims),
};

/// Reads: what this system can do (`Config::can`): whether it changes anything at all, whether the kind
///   was opened here (`ONLY_KINDS`), whether the platform carries out the kind's method, and for the
///   Trash, whether there is one or a folder of sparekit's own to hold what goes.
/// Applies to: every resource its kind lets go or stops; one with no method gets nothing. Asked as the
///   evidence is settled. The worktree provider asks it of each worktree itself.
/// Finds: not_here or no_trash, both review: shown, and it stays, a question for a person rather than
///   something that wasn't looked at. A reason already given isn't given twice.
/// Couldn't look: none.
/// Tested by: src/checks.rs here_finds_a_kind_not_tried_on_this_system;
///   tests/cases.rs a_method_the_system_cant_carry_out_is_review_and_shown,
///   a_kind_not_opened_here_is_shown_under_review;
///   tests/items.rs simulators_are_not_acted_on_where_the_system_has_none,
///   without_a_trash_folder_android_items_are_kept;
///   tests/worktrees.rs a_kind_not_tried_on_this_system_is_shown_and_stays
pub const HERE: CheckDecl = CheckDecl {
    id: "here",
    applies: Applies::Every,
    question: "action",
    finds: &[("not_here", Type::Review), ("no_trash", Type::Review)],
    look: Look::Core(here),
};

/// Reads: the resource's measured size, what removing it would free (the blocks no file that stays
///   shares), and the smallest build folder the settings list.
/// Applies to: every resource its kind lets go; asked only when both sizes were measured and nothing
///   else keeps it.
/// Finds: all review. frees_nothing: it frees nothing of a size above zero. frees_little: it frees
///   under a twentieth of its size, and under that smallest size. other_disk isn't this look's: the
///   provider says it as it sets the Trash, when the resource is on another disk than the Trash.
/// Couldn't look: none. With sizes not measured it isn't asked, and the evidence says the question is off.
/// Tested by: src/checks.rs worth_finds_what_frees_little
pub const WORTH: CheckDecl = CheckDecl {
    id: "worth",
    applies: Applies::Every,
    question: "worth",
    finds: &[("frees_little", Type::Review), ("frees_nothing", Type::Review), ("other_disk", Type::Review)],
    look: Look::Core(worth),
};

/// Reads: nothing of its own: the provider of a kind that is only shown records why, as it finds it.
/// Applies to: every resource of a kind that is only shown, and no other.
/// Finds: one holding for each such kind, all review, saying why it isn't removed: its own tool cleans
///   it (a tool's cache), or it isn't sparekit's call (an Xcode archive, a device backup, a Python
///   version, an agent's data, a virtual machine).
/// Couldn't look: none.
/// Tested by: tests/caches.rs package_caches_are_shown_with_their_command_and_never_removed;
///   tests/tools.rs archives_are_only_shown, a_recent_or_open_model_is_kept_and_agent_data_is_only_shown;
///   tests/items.rs vms_are_shown_and_never_removed;
///   src/evidence.rs a_kind_only_shown_is_asked_only_why_and_whether_it_is_off_and_never_goes
pub const REPORT_ONLY: CheckDecl = CheckDecl {
    id: "report_only",
    applies: Applies::Every,
    question: "action",
    finds: &[("archive_report_only", Type::Review), ("backup_report_only", Type::Review), ("cache_report_only", Type::Review), ("python_report_only", Type::Review), ("ai_report_only", Type::Review), ("vm_computer_report_only", Type::Review), ("vm_report_only", Type::Review)],
    look: Look::Recorded,
};

/// Reads: the last time it was used, as its provider reads it. A repo's build folder: the repo's git
///   index, HEAD and HEAD reflog, and the folder's upper levels. Xcode's folders, tool installs and
///   system images, their dates (DerivedData also its logs, index and products). A simulator: simctl's
///   last boot or use, and its device.plist. An emulator: the newest file in its folder. A model: the
///   newest read or write of any file in it.
/// Applies to: the kinds that choose it, against the kind's own limit in days (build folders, tools,
///   devices, models). A limit of no days turns it off. A simulator runtime nothing has booted on has no
///   date, and isn't asked.
/// Finds: a use when it was used within the limit, said as recent, or repo_recent for a build folder,
///   installed_recent for an installed tool or system image, model_recent for a model.
/// Couldn't look: age_unknown, when its last use can't be read: not knowing when it was used is not
///   knowing that nobody uses it.
/// Tested by: tests/caches.rs derived_data_used_recently_is_kept_and_an_old_one_is_removable,
///   build_folder_of_a_repo_worked_on_recently_is_kept,
///   build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back;
///   tests/items.rs emulator_used_recently_is_kept_and_an_old_one_goes_with_its_ini,
///   runtime_used_recently_is_kept;
///   tests/tools.rs a_recent_or_open_model_is_kept_and_agent_data_is_only_shown;
///   tests/safety.rs a_model_read_three_weeks_ago_is_kept_by_its_own_longer_rule
pub const RECENT: CheckDecl = CheckDecl {
    id: "recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("recent", Type::Use), ("repo_recent", Type::Use), ("installed_recent", Type::Use), ("model_recent", Type::Use), ("age_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: the newest change of anything in a scratch folder, its folders included; links aren't followed.
/// Applies to: agents' scratch folders, against the settings' recent days; no days means nothing is recent.
/// Finds: recent, a use, when it changed within the limit.
/// Couldn't look: temp_unknown, when any part of the folder couldn't be read: then nothing is known.
/// Tested by: tests/tools.rs an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old
pub const TEMP_RECENT: CheckDecl = CheckDecl {
    id: "temp_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("recent", Type::Use), ("temp_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: when somebody last worked in the build folder's worktree: what git recorded (the last entry
///   of its HEAD reflog, its HEAD and folder; the index too when no record covers the worktree), every
///   changed or untracked file, its ignored files, and the build folder's upper levels. And the open
///   session that holds the worktree, with how long it has been quiet.
/// Applies to: the build folders of worktrees that stay, against a limit of their own
///   (`worktree_build_days`), which a lower recent-days setting doesn't lower.
/// Finds: wt_session_recent, a use, when the holding session worked within the limit; else wt_recent,
///   a use, when the worktree or the folder did. recent is declared too, and this provider doesn't give it.
/// Couldn't look: age_unknown, when no date at all could be read. wt_activity_unknown, on every build
///   folder of the worktree, when its changes, its last touch, or the holding session's time couldn't
///   be read.
/// Tested by: tests/caches.rs a_session_active_lately_or_at_an_unknown_time_keeps_the_build_folders,
///   any_recent_work_in_the_worktree_keeps_its_build_folders,
///   a_rewritten_index_is_not_work_when_the_session_is_known_to_be_quiet,
///   work_after_the_scan_keeps_the_build_folder
pub const TREE_BUILD_RECENT: CheckDecl = CheckDecl {
    id: "tree_build_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("age_unknown", Type::Unknown), ("recent", Type::Use), ("wt_activity_unknown", Type::Unknown), ("wt_recent", Type::Use), ("wt_session_recent", Type::Use)],
    look: Look::Recorded,
};

/// Reads: how long a process has run, from the process list. For an agent session, when its own record
///   says it last worked, not how long it has run. For a booted simulator, its boot (simctl's, or its
///   first process's start) and the newest change in its data folder.
/// Applies to: the processes stopped (`provider::STOP`) and booted simulators (`provider::SIMULATOR`).
/// Finds: proc_young, a use: it has run under the settings' hours. sim_used_recent, a use: a
///   simulator's data changed within those hours. session_recent, review: a session quiet under its
///   own limit.
/// Couldn't look: proc_age_unknown, when a simulator's boot can't be told. sim_use_unknown, when its
///   data can't be read: not known is not old.
/// Tested by: src/procs.rs what_keeps_a_process, simulators_by_boot_time,
///   a_simulator_used_lately_is_kept_whatever_its_boot;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered
pub const PROC_RECENT: CheckDecl = CheckDecl {
    id: "proc_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("proc_age_unknown", Type::Unknown), ("proc_young", Type::Use), ("session_recent", Type::Review), ("sim_use_unknown", Type::Unknown), ("sim_used_recent", Type::Use)],
    look: Look::Recorded,
};

/// Reads: every process's working folder and the machine's open files, once a scan.
/// Applies to: repos' build folders, Xcode's folders, tool installs, agents' scratch folders, and the
///   build folders of worktrees that stay.
/// Finds: all uses. procs_in_repo: a process works in the repo a build folder belongs to; failing that,
///   a file open in the folder (files_open). temp_in_use: a process works in a scratch folder or has a
///   file of it open. wt_in_use: one does in the worktree a build folder belongs to. For Xcode's folders
///   and tool installs, a file open in it answers, said as files_open.
/// Couldn't look: a list couldn't be read. procs_unknown_repo for a repo's build folder or a scratch
///   folder, wt_in_use_unknown for a worktree's, and open_unknown for Xcode's folders and tool installs.
/// Tested by: tests/caches.rs a_process_in_the_worktree_or_with_a_file_open_in_it_keeps_the_build_folders,
///   a_repos_build_folder_with_a_file_in_use_is_kept,
///   build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back;
///   tests/tools.rs an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old
pub const PROC_INSIDE: CheckDecl = CheckDecl {
    id: "proc_inside",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("procs_in_repo", Type::Use), ("procs_unknown_repo", Type::Unknown), ("temp_in_use", Type::Use), ("wt_in_use", Type::Use), ("wt_in_use_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: the machine's open files, against the model's folder and every file that goes with it (its
///   blobs in Hugging Face's shared store).
/// Applies to: AI models.
/// Finds: model_open, a use, naming the program and its pid.
/// Couldn't look: the list couldn't be read. The provider then says open_unknown, which `open` declares.
/// Tested by: tests/tools.rs a_recent_or_open_model_is_kept_and_agent_data_is_only_shown,
///   a_model_goes_with_its_own_files_and_leaves_the_shared_ones
pub const MODEL_OPEN: CheckDecl = CheckDecl {
    id: "model_open",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("model_open", Type::Use)],
    look: Look::Recorded,
};

/// Reads: simctl's list of simulators and their state. For an Android emulator, the pid in its lock
///   file if that process lives, else the process list, for one started with its name
///   (`-avd <name>` or `@<name>`).
/// Applies to: iOS simulators, simulator runtimes and Android emulators.
/// Finds: all uses. booted: a simulator isn't shut down. devices_booted: a simulator on the runtime
///   isn't. emulator_running: the emulator runs.
/// Couldn't look: procs_unknown, when the lock names no live process and the process list can't be read.
/// Tested by: tests/items.rs simulator_running_or_booted_after_the_scan_is_kept,
///   running_emulator_is_kept_by_command_line_and_by_lock_file,
///   runtime_is_kept_while_its_simulators_have_apps_or_run_and_removed_when_not,
///   simulator_shut_down_goes_with_simctl_delete_and_one_with_apps_is_the_users_to_decide
pub const DEVICE_RUNNING: CheckDecl = CheckDecl {
    id: "device_running",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("booted", Type::Use), ("devices_booted", Type::Use), ("emulator_running", Type::Use), ("procs_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: the process list and each process's tree: terminals, processor time, network connections,
///   what runs under it. For an agent session, its record and what each process under it is to it. For
///   a booted simulator, the processes that name it or address every booted one, Simulator's window,
///   and its own processes' processor time.
/// Applies to: the processes stopped (`provider::STOP`) and booted simulators (`provider::SIMULATOR`).
/// Finds: uses. proc_self (sparekit runs under it), proc_agent_inside (an agent does), proc_window (an
///   emulator's window, or Simulator open, which holds every booted one), proc_tty (an open terminal),
///   proc_connected (connections from outside its tree; adb alone is no one), proc_busy (it works
///   now), sim_held (a process holds the simulator). For an agent session, review: session_busy (its
///   record says it works or waits), session_running (something it was asked to run still runs),
///   session_shared (another program uses a server under it). proc_tests is declared, and nothing
///   finds it.
/// Couldn't look: proc_net_unknown and session_share_unknown, when the connections can't be read;
///   session_role_unknown, when a process under a session is told neither as its own nor as asked.
/// Tested by: src/procs.rs what_keeps_a_process, an_emulator_with_a_window_stays,
///   an_emulator_someone_talks_to_stays_and_adb_alone_is_no_one, a_simulator_a_process_names_is_kept,
///   a_simulator_with_its_window_open_is_kept_and_window_titles_unread_keep_every_one,
///   a_quiet_session_is_told_from_one_with_work_in_it, an_idle_server_whose_starter_ended_can_be_stopped;
///   tests/cases.rs a_server_two_sessions_share_is_never_ended,
///   a_process_whose_role_cant_be_told_keeps_the_stop;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered
pub const PROC_USE: CheckDecl = CheckDecl {
    id: "proc_use",
    applies: Applies::Chosen,
    question: "use",
    finds: &[("proc_agent_inside", Type::Use), ("proc_busy", Type::Use), ("proc_connected", Type::Use), ("proc_net_unknown", Type::Unknown), ("proc_self", Type::Use), ("proc_tests", Type::Use), ("proc_tty", Type::Use), ("proc_window", Type::Use), ("session_busy", Type::Review), ("sim_held", Type::Use), ("session_role_unknown", Type::Unknown), ("session_running", Type::Review), ("session_share_unknown", Type::Unknown), ("session_shared", Type::Review)],
    look: Look::Recorded,
};

/// Reads: what may need an installed tool or version: the projects under the build roots (their Gradle
///   files and wrapper, Android API levels and build tools, Node version files, Rust toolchain files),
///   rustup's settings (its default and folder overrides), Playwright's list of installs and the
///   browsers each asks for, the Node manager's default, the `claude` link in the user's bin folder,
///   and which device support folder Xcode copied last.
/// Applies to: Xcode device support, Android NDKs, Playwright browsers, Rust toolchains, Gradle
///   distributions, parts of the Android SDK, Node versions and Claude Code versions.
/// Finds: uses. version_used (a project names it), version_default and rust_default (its tool's
///   default), version_newest (the newest of its line), newest_support (the device support copied
///   last, for each platform), playwright_used (an install asks for it). Review: version_globals, a
///   Node version that holds packages installed globally.
/// Couldn't look: what may need it can't be told. ndk_unclear, a project builds native code with no
///   NDK version written; sdk_unclear, a project's API level or build tools can't be followed;
///   playwright_unclear, no list of installs, or one couldn't be read; version_unclear, the Node
///   manager's default or a project's ask isn't a version number, or the claude link can't be followed;
///   rust_no_default, rustup's settings name no default; no_rustup, rustup isn't found.
/// Tested by: tests/tools.rs an_ndk_goes_only_when_no_project_may_need_it,
///   old_gradles_and_sdk_parts_go_when_no_project_names_them, node_versions_stay_when_anything_may_use_them,
///   old_claude_code_versions_go_and_the_one_in_use_stays, a_browser_no_playwright_install_asks_for_goes,
///   rust_toolchains_go_through_rustup; tests/caches.rs the_newest_device_support_is_kept
pub const NEEDED: CheckDecl = CheckDecl {
    id: "needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("ndk_unclear", Type::Unknown), ("newest_support", Type::Use), ("no_rustup", Type::Unknown), ("playwright_unclear", Type::Unknown), ("playwright_used", Type::Use), ("rust_default", Type::Use), ("rust_no_default", Type::Unknown), ("sdk_unclear", Type::Unknown), ("version_default", Type::Use), ("version_globals", Type::Review), ("version_newest", Type::Use), ("version_unclear", Type::Unknown), ("version_used", Type::Use)],
    look: Look::Recorded,
};

/// Reads: each simulator's data folder (its apps, and its photos past the samples it comes with);
///   simctl's runtimes (whether one may be deleted, and the simulators on it); and the emulators'
///   settings, for the system image each uses.
/// Applies to: iOS simulators, simulator runtimes and Android system images.
/// Finds: devices_with_apps, a use: simulators on the runtime hold apps. used_by_avds, a use: an
///   emulator uses the image. Review: device_yours, a simulator that holds apps or photos, which only
///   the user can judge before `simctl delete`, which is final; not_deletable, a runtime simctl doesn't
///   say may be deleted.
/// Couldn't look: a simulator's apps or photos folder that is there but can't be read
///   (device_unread), and on a runtime, a simulator of it so (devices_unread). A folder that
///   isn't there is an empty one.
/// Tested by: tests/items.rs
///   simulator_shut_down_goes_with_simctl_delete_and_one_with_apps_is_the_users_to_decide,
///   runtime_is_kept_while_its_simulators_have_apps_or_run_and_removed_when_not,
///   unused_android_image_goes_to_the_trash_used_one_is_kept,
///   a_simulator_whose_apps_cant_be_read_is_kept_as_unknown
pub const DEVICE_NEEDED: CheckDecl = CheckDecl {
    id: "device_needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("device_yours", Type::Review), ("devices_with_apps", Type::Use), ("not_deletable", Type::Review), ("used_by_avds", Type::Use), ("device_unread", Type::Unknown), ("devices_unread", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: whether a model's files are laid out as its program reads them. For Hugging Face, the marker
///   its shared blob store leaves, and which blobs each model links to (one another model links to
///   stays); for LM Studio, its folders.
/// Applies to: AI models.
/// Finds: model_imported, review, on every LM Studio model: one converted or trained there is kept
///   beside downloaded ones, and nothing tells them apart. A tool's single model file finds nothing.
/// Couldn't look: hf_layout, when the blob store's marker says another layout, or is missing or
///   unreadable while the store is there.
/// Tested by: tests/tools.rs an_unknown_hugging_face_layout_is_kept,
///   a_recent_or_open_model_is_kept_and_agent_data_is_only_shown,
///   a_model_goes_with_its_own_files_and_leaves_the_shared_ones
pub const MODEL_NEEDED: CheckDecl = CheckDecl {
    id: "model_needed",
    applies: Applies::Chosen,
    question: "needed",
    finds: &[("hf_layout", Type::Unknown), ("model_imported", Type::Review)],
    look: Look::Recorded,
};

/// Reads: git, in the folder's repo or worktree: whether it ignores the folder and tracks anything in
///   it. Then, only when nothing else keeps it, the whole folder: git repos inside (a clean Swift package
///   checkout doesn't count), local files no build makes again (a `.env`, a key, names the user added),
///   and finished packages. For a worktree's build folder, also whether the worktree is locked.
/// Applies to: repos' build folders and the build folders of worktrees that stay.
/// Finds: values: build_local_files and release_files, named. Review: not_ignored (git doesn't ignore
///   it, or listing what it tracks failed), tracked_files, nested_repo (a repo inside may hold
///   commits), wt_locked. wt_changes_stay and wt_session_stays are declared as values, but the provider
///   writes them as facts that say what stays, and they keep nothing.
/// Couldn't look: build_unread_unknown, when part of the folder couldn't be read; release_files_unknown,
///   when the search for packages couldn't finish.
/// Tested by: tests/caches.rs locked_tracked_unignored_or_holding_a_repo_keeps_the_build_folder,
///   a_build_named_folder_that_git_tracks_is_kept,
///   a_repos_build_folder_is_judged_by_what_is_in_it_and_by_its_own_use,
///   a_build_folder_with_a_finished_package_is_kept_and_names_it,
///   a_worktree_build_folder_with_a_finished_package_is_kept,
///   a_clean_downloaded_package_copy_does_not_keep_the_build_folder_but_work_in_it_does,
///   build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back;
///   tests/cases.rs what_cant_be_read_is_an_unknown_holding
pub const WORK: CheckDecl = CheckDecl {
    id: "work",
    applies: Applies::Chosen,
    question: "work",
    finds: &[("build_local_files", Type::Value), ("build_unread_unknown", Type::Unknown), ("nested_repo", Type::Review), ("not_ignored", Type::Review), ("release_files", Type::Value), ("release_files_unknown", Type::Unknown), ("tracked_files", Type::Review), ("wt_changes_stay", Type::Value), ("wt_locked", Type::Review), ("wt_session_stays", Type::Value)],
    look: Look::Recorded,
};

/// Reads: every holder's records of sessions: the ids of those running, and of those an app lists as
///   open and not archived. A scratch folder is a session's when a session id names it
///   (`<project>/<session id>`), or when it lies under `s/`.
/// Applies to: agents' scratch folders.
/// Finds: uses. temp_session_open: the session that made it runs. temp_session_idle: an app still lists
///   that session as open. A session that ended, or a folder no session id names, is said as a fact,
///   and keeps nothing.
/// Couldn't look: temp_sessions_unknown, on every scratch folder, when a list of running or open
///   sessions is there and couldn't be read.
/// Tested by: tests/tools.rs an_agents_scratch_folder_goes_only_when_nothing_uses_it_and_it_is_old
pub const TEMP_SESSION: CheckDecl = CheckDecl {
    id: "temp_session",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("temp_session_idle", Type::Use), ("temp_session_open", Type::Use), ("temp_sessions_unknown", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: the lists of sessions a worktree's build folder could be named in: what the worktree's own
///   look found there and couldn't read, as the worktree keeps it (`kept_by`).
/// Applies to: the build folders of worktrees that stay.
/// Finds: none: everything it gives is unknown.
/// Couldn't look: unread_sessions, unread_desktop or unread_chat, when a holder's list of running
///   sessions, of worktree leases or of conversations couldn't be read; wt_session_unread, when the
///   session a lease names couldn't be read. Each goes on every build folder of the worktree: a folder
///   is offered on being quiet, which can't be told without the list.
/// Tested by: tests/caches.rs build_folders_of_a_dirty_worktree_held_by_a_quiet_session_go_and_come_back;
///   tests/worktrees.rs a_desktop_session_file_that_cannot_be_read_keeps_its_worktree
pub const TREE_SESSION: CheckDecl = CheckDecl {
    id: "tree_session",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("unread_chat", Type::Unknown), ("unread_desktop", Type::Unknown), ("unread_sessions", Type::Unknown), ("wt_session_unread", Type::Unknown)],
    look: Look::Recorded,
};

/// Reads: for a dev server, an MCP server or a shell, the system's list of services and its program's
///   name; for an emulator, whether what started it still runs. For an agent session, its own record,
///   whether an app has it open to start it again, and whether its conversation is on disk.
/// Applies to: the processes stopped (`provider::STOP`). Not to a booted simulator: no source tells who
///   booted it.
/// Finds: proc_parent, a use: a hidden emulator whose starter still runs. Review: proc_server_yours, a
///   server people also start for themselves and leave on; session_elsewhere, a session no app starts
///   again; session_unsaved, one whose conversation isn't on disk; session_no_record, one whose agent
///   keeps no record of when it last worked, which is shown and asked nothing more.
/// Couldn't look: proc_launchd_unknown, when the list of services can't be read.
/// Tested by: src/procs.rs what_keeps_a_process, an_emulator_with_a_window_stays,
///   a_server_people_leave_on_is_theirs_to_decide, a_quiet_session_is_told_from_one_with_work_in_it,
///   an_idle_server_whose_starter_ended_can_be_stopped;
///   tests/sessions.rs only_a_quiet_session_that_can_come_back_is_offered
pub const PROC_MADE_BY: CheckDecl = CheckDecl {
    id: "proc_made_by",
    applies: Applies::Chosen,
    question: "made_by",
    finds: &[("proc_launchd_unknown", Type::Unknown), ("proc_parent", Type::Use), ("proc_server_yours", Type::Review), ("session_elsewhere", Type::Review), ("session_no_record", Type::Review), ("session_unsaved", Type::Review)],
    look: Look::Recorded,
};

/// Reads: `git status --porcelain` in the worktree.
/// Applies to: worktrees.
/// Finds: tree_dirty, review, with the number of changed and untracked files.
/// Couldn't look: tree_dirty_unknown, when git status fails.
/// Tested by: tests/worktrees.rs untracked_file_blocks_removal,
///   changes_after_the_scan_are_caught_by_the_recheck, merged_clean_worktree_is_removed_and_logged
pub const TREE_CHANGES: CheckDecl = CheckDecl {
    id: "tree_changes",
    applies: Applies::Chosen,
    question: "changes",
    finds: &[("tree_dirty", Type::Review), ("tree_dirty_unknown", Type::Unknown)],
    look: Look::Worktree,
};

/// Reads: every process's working folder and the machine's open files, sparekit's own left out, and
///   the running sessions whose records say they work in the worktree.
/// Applies to: worktrees.
/// Finds: all review. tree_proc: a process works in it. tree_proc_open: a program has a file of it
///   open. tree_proc_desktop: a session the desktop app started. tree_proc_claude: an agent's session,
///   named by its record.
/// Couldn't look: tree_procs_unknown, when either list couldn't be read. With process checks turned
///   off the question is off, and keeps it too.
/// Tested by: tests/worktrees.rs process_working_inside_blocks_removal,
///   process_that_starts_after_the_scan_blocks_removal, a_file_of_the_worktree_open_elsewhere_blocks_removal,
///   running_claude_code_session_is_named
pub const TREE_PROCESSES: CheckDecl = CheckDecl {
    id: "tree_processes",
    applies: Applies::Chosen,
    question: "processes",
    finds: &[("tree_proc", Type::Review), ("tree_proc_claude", Type::Review), ("tree_proc_desktop", Type::Review), ("tree_proc_open", Type::Review), ("tree_procs_unknown", Type::Unknown)],
    look: Look::Worktree,
};

/// Reads: each holder's records of the sessions running now; asked once for each holder whose records
///   sparekit reads.
/// Applies to: worktrees.
/// Finds: none: a session running in the worktree is a process in it (tree_processes).
/// Couldn't look: unread_sessions, when a holder's list of running sessions is there and couldn't be
///   read: any of them may work in this worktree, so it keeps every one.
/// Tested by: tests/worktrees.rs a_worktree_that_may_go_answered_every_question_with_nothing;
///   src/evidence.rs every_reason_a_worktree_stays_belongs_to_a_question
pub const TREE_SESSIONS: CheckDecl = CheckDecl {
    id: "tree_sessions",
    applies: Applies::Chosen,
    question: "sessions",
    finds: &[("unread_sessions", Type::Unknown)],
    look: Look::Worktree,
};

/// Reads: each holder's records of the sessions that hold worktrees (the desktop app's leases), and the
///   session each lease names; asked once for each holder whose leases sparekit reads.
/// Applies to: worktrees.
/// Finds: all review, for every open session that holds it, not only the one that worked last.
///   tree_held_desktop: it holds it, with the days since it worked. tree_quiet_desktop: the same,
///   quiet seven days or more, and held all the same. tree_held_desktop_nodays: when it worked isn't
///   known. An archived session holds nothing.
/// Couldn't look: unread_desktop, when a holder's lease records couldn't be read or are in a version
///   sparekit doesn't know; wt_session_unread, when the session a lease names couldn't be read.
/// Tested by: tests/worktrees.rs open_desktop_session_holds_its_worktree_however_old,
///   archived_desktop_session_releases_its_worktree, unknown_registry_schema_keeps_the_worktree,
///   a_desktop_session_file_that_cannot_be_read_keeps_its_worktree,
///   every_session_that_holds_a_worktree_is_in_its_evidence_not_only_the_last;
///   tests/safety.rs a_registry_that_is_there_and_cannot_be_opened_keeps_the_worktree
pub const TREE_DESKTOP: CheckDecl = CheckDecl {
    id: "tree_desktop",
    applies: Applies::Chosen,
    question: "desktop",
    finds: &[("tree_held_desktop", Type::Review), ("tree_held_desktop_nodays", Type::Review), ("tree_quiet_desktop", Type::Review), ("unread_desktop", Type::Unknown), ("wt_session_unread", Type::Unknown)],
    look: Look::Worktree,
};

/// Reads: each holder's lists of the conversations an agent has open, and the folder each works in;
///   asked once for each holder whose conversations sparekit reads.
/// Applies to: worktrees.
/// Finds: all review, for every open conversation that works in it. tree_held_chat: with the days
///   since it was active. tree_quiet_chat: quiet seven days or more, and held all the same.
///   tree_held_chat_nodays: when it was active isn't known. An archived conversation holds nothing.
/// Couldn't look: unread_chat, when a holder's list of conversations is there and couldn't be read, or
///   is in a version sparekit doesn't know: it keeps every worktree.
/// Tested by: tests/worktrees.rs an_open_codex_thread_holds_its_worktree_and_an_archived_one_does_not,
///   an_open_antigravity_conversation_holds_its_worktree_and_an_archived_one_does_not,
///   an_open_cursor_chat_holds_its_worktree_and_an_archived_one_does_not,
///   an_unreadable_codex_record_is_reported_and_keeps_every_worktree,
///   chats_of_a_cursor_sparekit_does_not_read_keep_every_worktree
pub const TREE_CHAT: CheckDecl = CheckDecl {
    id: "tree_chat",
    applies: Applies::Chosen,
    question: "chat",
    finds: &[("tree_held_chat", Type::Review), ("tree_held_chat_nodays", Type::Review), ("tree_quiet_chat", Type::Review), ("unread_chat", Type::Unknown)],
    look: Look::Worktree,
};

/// Reads: the dates of the worktree's folder and of its git index, HEAD and HEAD reflog.
/// Applies to: worktrees no holder's record covers: a record says whether a session uses it, and
///   recent work counts only without one. The limit is the settings' recent days; no days turns it off.
/// Finds: tree_held_recent, review: worked on within the limit.
/// Couldn't look: none. With no date read at all, nothing is said, and it isn't held.
/// Tested by: tests/worktrees.rs recently_touched_worktree_counts_as_held,
///   a_worktree_that_may_go_answered_every_question_with_nothing
pub const TREE_RECENT: CheckDecl = CheckDecl {
    id: "tree_recent",
    applies: Applies::Chosen,
    question: "recent",
    finds: &[("tree_held_recent", Type::Review)],
    look: Look::Worktree,
};

/// Reads: git's list of worktrees (a lock and its reason, a detached HEAD, the commit), and whether the
///   worktree's commit is in the default branch.
/// Applies to: worktrees.
/// Finds: all review. tree_locked, or tree_locked_reason with the reason git keeps: the worktree is
///   locked. tree_detached: commits on no branch, its HEAD detached and not known to be merged.
///   tree_no_head: git names no commit for it.
/// Couldn't look: none.
/// Tested by: tests/worktrees.rs locked_worktree_is_kept, detached_head_with_own_commits_is_kept,
///   merged_clean_worktree_is_removed_and_logged
pub const TREE_GIT: CheckDecl = CheckDecl {
    id: "tree_git",
    applies: Applies::Chosen,
    question: "git",
    finds: &[("tree_detached", Type::Review), ("tree_locked", Type::Review), ("tree_locked_reason", Type::Review), ("tree_no_head", Type::Review)],
    look: Look::Worktree,
};

/// Reads: `git status --ignored` in the worktree: ignored files outside its build folders, and packages
///   git lists one by one inside one. Then, only when nothing else keeps it, its build folders: local
///   files no build makes again, git repos inside, and finished packages.
/// Applies to: worktrees. When something else keeps one, its build folders aren't read, and the
///   question says it skipped them.
/// Finds: all review. tree_ignored: ignored files that aren't build output and can't be copied out
///   (over the save limit, or not measured); smaller ones are copied out and come back on restore.
///   tree_release: finished packages. wt_nested_repo: a repo in a build folder, which may hold commits.
/// Couldn't look: wt_ignored_unlisted, when git couldn't list the ignored files; wt_build_unreadable,
///   when a build folder couldn't be read in full; tree_release_unknown, when the search for packages
///   couldn't finish.
/// Tested by: tests/worktrees.rs ignored_files_too_large_to_copy_keep_the_worktree,
///   ignored_files_that_are_not_build_output_are_copied_out_and_restored,
///   a_finished_package_in_a_build_folder_keeps_the_worktree,
///   a_repo_inside_a_build_folder_keeps_the_worktree, ignored_build_output_does_not_block;
///   tests/safety.rs a_build_folder_that_cannot_be_read_keeps_the_worktree,
///   a_package_ignored_on_its_own_in_a_build_folder_keeps_the_worktree
pub const TREE_FILES: CheckDecl = CheckDecl {
    id: "tree_files",
    applies: Applies::Chosen,
    question: "files",
    finds: &[("tree_ignored", Type::Review), ("tree_release", Type::Review), ("tree_release_unknown", Type::Unknown), ("wt_build_unreadable", Type::Unknown), ("wt_ignored_unlisted", Type::Unknown), ("wt_nested_repo", Type::Review)],
    look: Look::Worktree,
};

/// Reads: the kinds the user turned off in the settings.
/// Applies to: every resource, of every kind, the worktree too. Asked as the evidence is settled: at
///   the scan, and again right before acting. The scan says it of a worktree itself.
/// Finds: kind_off, a use, put first: the user keeps it, as with "always keep". The rows of a kind
///   turned off are left out once everything is decided; what would take one along is kept by `inside`.
/// Couldn't look: none.
/// Tested by: tests/cases.rs a_kind_that_is_off_is_not_listed_offered_or_acted_on;
///   tests/providers.rs a_kind_turned_off_changes_only_its_own_rows_and_what_holds_them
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
    // Unix only: the item's method is open on Unix and not yet on Windows (stage 9.3).
    #[cfg(unix)]
    fn here_finds_a_kind_not_tried_on_this_system() {
        let mut c = cfg();
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        assert!(codes(&here(&item("build-dir", Some("/x")), &f)).is_empty());
        c.only_kinds = vec!["node-version".into()];
        let f = Facts { cfg: &c, open: &Ok(vec![]), claims: None };
        assert_eq!(codes(&here(&item("build-dir", Some("/x")), &f)), ["not_here"]);
    }

    #[test]
    // Unix only: its paths are written the Unix way.
    #[cfg(unix)]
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
