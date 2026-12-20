//! Build folders inside worktrees that stay. A worktree with uncommitted work, or one an
//! open session holds, is never offered whole; its `target` and `node_modules` can still go
//! to the Trash when nobody has worked there for a while. The worktree itself, its branch
//! and every other file stay as they are.

use crate::caches::{build_dirs, build_output_checks, days, item, recent, trash, BUILD_DEPTH};
use crate::classify::{classify, Ctx};
use crate::config::Config;
use crate::discover::find_one;
use crate::git;
use crate::hosts::{self, CwdProc};
use crate::model::{Fact, Resource, Worktree};
use crate::size::BUILD_DIRS;
use crate::util::{each, newest_mtime, now_secs, tilde};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const KIND: &str = "worktree-build";

/// How deep inside a build folder its last use is looked for (`target/debug/deps`).
pub(crate) const USED_DEPTH: u32 = 3;

type OpenFiles = Result<Vec<CwdProc>, String>;

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}


/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[
    ("build_worktree", "in the worktree {path}, which stays"),
    ("package_copies", "holds {n} downloaded package copy(ies), checked: no changes or commits of yours"),
    ("wt_activity_unknown", "couldn't tell when its worktree was last worked on"),
    ("wt_in_use_unknown", "couldn't check which processes use its worktree"),
    ("wt_locked", "its worktree is locked in git"),
];

/// Found from: the build folders inside each worktree the scan keeps, found by the worktrees
///   provider: one source, git. Listed only while caches are on.
/// The owner's word: a worktree kept for uncommitted work, or by an open session quiet for 7
///   days, keeps its git-ignored build folders no more (2026-12-15); a Swift package its
///   package manager downloaded, clean, is the one repo allowed inside (2026-12-15); a policy
///   may remove it (2026-12-18).
/// Tested by: tests/caches.rs build_folders_of_a_dirty_worktree_held_by_a_quiet_session_go_and_come_back,
///   a_worktree_that_can_go_whole_does_not_list_its_build_folders,
///   a_clean_downloaded_package_copy_does_not_keep_the_build_folder_but_work_in_it_does
pub const KIND_DECL: crate::provider::Kind = crate::provider::Kind { id: KIND, name: "build folder of a worktree", action: crate::provider::Action::Trash, checks: &["proc_inside", "tree_session", "tree_build_recent", "work"], loses: &["build_output"], comes_back: &["cb_build"], gone: &["gone_nothing"] };

/// The build folders inside the worktrees that stay, and the source they are listed under.
/// It reads what the engine concluded of each worktree, and nothing of how: who holds it,
/// since when, and what wasn't read.
pub fn found(look: &mut crate::provider::Look) -> crate::provider::Found {
    if !look.cfg.caches {
        return vec![];
    }
        let (mb, d) = (look.cfg.min_build_bytes / (1024 * 1024), look.cfg.worktree_build_days);
        look.sources.push(crate::model::Source::new(
            "worktree-builds",
            KIND,
            "s_wtBuild",
            &[("mb", mb.to_string()), ("d", d.to_string())],
            format!("Build folders of {mb} MB or more inside the worktrees that stay: offered once nobody has worked there, and the session holding it has been quiet, for {d} days"),
        ));
    discover(look.cfg, &look.worktrees).into_iter().map(|(i, p)| (i, Some(p))).collect()
}

/// The build folders of every worktree the scan keeps. One that is removable whole takes its
/// build folders with it, so they aren't listed again.
pub fn discover(cfg: &Config, worktrees: &[Worktree]) -> Vec<(Resource, PathBuf)> {
    // Turned off, they are found in every worktree: one that would go whole takes them along,
    // so it is kept too (`scan::reach_inside`).
    let kept: Vec<&Worktree> = worktrees.iter().filter(|w| !w.removable || cfg.off(KIND)).collect();
    if !cfg.caches || kept.is_empty() {
        return vec![];
    }
    let open = open_files(cfg);
    each(&kept, |w| of(cfg, w, &open)).into_iter().flatten().collect()
}

/// The item for this id as it is now: fresh processes, sessions and git.
pub fn find(cfg: &Config, old: &Resource) -> Option<Resource> {
    let dir = old.path.as_ref()?;
    let top = git::run(dir.parent()?, &["rev-parse", "--show-toplevel"]).ok()?;
    let found = find_one(Path::new(top.trim())).ok()?;
    let w = classify(&Ctx::new(cfg), &found);
    of(cfg, &w, &open_files(cfg)).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
}

fn open_files(cfg: &Config) -> OpenFiles {
    if cfg.check_processes {
        hosts::open_files()
    } else {
        Ok(vec![])
    }
}

fn of(cfg: &Config, w: &Worktree, open: &OpenFiles) -> Vec<(Resource, PathBuf)> {
    let mut dirs = Vec::new();
    build_dirs(w.dir(), BUILD_DEPTH, &mut dirs);
    if dirs.is_empty() {
        return vec![];
    }
    let shared = worktree_blockers(w, open);
    let touched = worktree_touched(w);
    dirs.into_iter().map(|d| (build_item(cfg, w, &d, &shared, touched), d)).collect()
}

/// What keeps every build folder of this worktree.
fn worktree_blockers(w: &Worktree, open: &OpenFiles) -> Vec<Fact> {
    let mut b = Vec::new();
    let using = w.wt().in_use.first().map(|p| (p.pid, p.command.clone())).or_else(|| {
        // A program started from `target`, or one with a file open, may stand elsewhere.
        let p = hosts::using(open.as_ref().ok()?, w.dir())?;
        Some((p.pid, p.command.clone()))
    });
    if let Some((pid, command)) = using {
        b.push(Fact::new("wt_in_use", &[("pid", pid.to_string()), ("command", command)]));
    }
    if w.wt().in_use_unknown || open.is_err() {
        b.push(f("wt_in_use_unknown"));
    }
    if w.wt().locked.is_some() {
        b.push(f("wt_locked"));
    }
    // Uncommitted work doesn't keep a build folder, but not knowing what changed does: when
    // it changed is part of telling whether someone is working here.
    if w.wt().dirty.is_none() || w.wt().last_touched.is_none() || w.wt().held.as_ref().is_some_and(|h| h.days.is_none()) {
        b.push(f("wt_activity_unknown"));
    }
    // A list of sessions that couldn't be read may hold one that worked here today. The
    // folder is offered on being quiet, and that can't be known without the list.
    b.extend(w.wt().kept_by.iter().filter(|k| k.code.starts_with("unread_") || k.code == "wt_session_unread").cloned());
    b
}

/// When git last recorded work in the worktree: its folder, its HEAD, and the last entry of
/// its HEAD reflog (every commit, checkout, reset and merge). The dates of the index and of
/// the reflog file say less: `git status` in another program and `git gc` rewrite them with
/// nobody working. They count when no host record says when a session was last active, and
/// when the reflog can't be read.
fn git_touched(w: &Worktree) -> Option<u64> {
    if w.wt().held.as_ref().is_some_and(|h| h.by == "recent") {
        return w.wt().last_touched;
    }
    let exact = || {
        let g = PathBuf::from(git::run(w.dir(), &["rev-parse", "--absolute-git-dir"]).ok()?.trim());
        let log = fs::read(g.join("logs/HEAD")).ok()?;
        let log = String::from_utf8_lossy(&log);
        // `<old> <new> <name> <email> <unix seconds> <zone>\t<message>`
        let who = log.lines().last()?.split('\t').next()?;
        let entry: u64 = who.rsplit(' ').nth(1)?.parse().ok()?;
        Some(entry.max(newest_mtime([w.dir(), &g.join("HEAD")])?))
    };
    exact().or(w.wt().last_touched)
}

/// When somebody last worked in the worktree: what git recorded, every changed or untracked
/// file (an editor leaves no other trace), and ignored files like `.env`.
fn worktree_touched(w: &Worktree) -> Option<u64> {
    let mut paths: Vec<PathBuf> = w.wt().ignored_other.iter().map(|p| w.dir().join(p)).collect();
    if let Ok(out) = git::run(w.dir(), &["status", "--porcelain", "-z", "--untracked-files=all"]) {
        let mut fields = out.split('\0');
        while let Some(e) = fields.next() {
            let Some(p) = e.get(3..) else { continue };
            if e.starts_with('R') || e.starts_with('C') {
                fields.next(); // The old name.
            }
            // A deleted file shows only in the folder it was in.
            let full = w.dir().join(p);
            paths.extend(full.ancestors().take_while(|a| crate::util::inside(a, w.dir())).find(|a| fs::symlink_metadata(a).is_ok()).map(Path::to_path_buf));
        }
    }
    // A link counts by its own date, not by what it points at.
    paths.iter().filter_map(|p| modified(&fs::symlink_metadata(p).ok()?)).max().max(git_touched(w))
}

fn build_item(cfg: &Config, w: &Worktree, dir: &Path, shared: &[Fact], touched: Option<u64>) -> Resource {
    let now = now_secs();
    let mut it = item(KIND, dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rel = dir.strip_prefix(w.dir()).map(|r| r.to_string_lossy().into_owned()).unwrap_or(name.clone());
    let wt = w.dir().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    it.name = format!("{wt}/{rel}");
    it.in_worktree = Some(w.id.clone());
    let last = touched.max(last_used(dir, USED_DEPTH));
    it.last_used = last;
    it.fingerprint = format!("{last:?}");
    it.holdings = shared.to_vec();

    let limit = cfg.worktree_build_days;
    let session = w.wt().held.as_ref().filter(|h| h.session.is_some());
    let session_days = session.and_then(|h| h.days);
    if let Some(d) = session_days.filter(|d| *d < limit as u64 && *d <= last.map_or(u64::MAX, |t| days(now, t))) {
        let title = session.and_then(|h| h.session.clone()).unwrap_or_default();
        it.holdings.push(Fact::new(
            "wt_session_recent",
            &[("session", title), ("days", d.to_string()), ("limit", limit.to_string())],
        ));
    } else if let Some(b) = recent(now, last, limit, "wt_recent") {
        it.holdings.push(b);
    }
    // The worktree's own: who works in it and whose session made it, in `shared`.
    it.looked_at(&["proc_inside", "tree_session", "tree_build_recent"]);
    build_output_checks(w.dir(), &rel, &mut it);
    // The slow check last, and only when it could change the answer.
    if it.holdings.is_empty() {
        contents(cfg, w.dir(), &rel, &mut it);
        it.looked_at(&["work"]);
    }

    it.facts.push(Fact::new("build_worktree", &[("path", tilde(w.dir()))]));
    if let Some(n) = w.wt().dirty.filter(|n| *n > 0) {
        it.facts.push(Fact::new("wt_changes_stay", &[("n", n.to_string())]));
    }
    if let Some(s) = session.and_then(|h| h.session.clone()) {
        it.facts.push(Fact::new("wt_session_stays", &[("session", s)]));
    }
    it.loses.push(Fact::new("build_output", &[("name", name.clone())]));
    let how = BUILD_DIRS.iter().find(|(n, _)| *n == name).map(|(_, h)| h.to_string()).unwrap_or_default();
    it.comes_back = Fact::new("cb_build", &[("name", name), ("how", how)]);
    trash(cfg, &mut it);
    it
}

/// What is inside a build folder that no build brings back: a git repo with commits, a
/// `.env` or a key, a finished package. It reads the whole folder, so it comes last.
pub(crate) fn contents(cfg: &Config, root: &Path, rel: &str, it: &mut Resource) {
    match package_copies(&root.join(rel)) {
        Err(NotCopies::Repo) => it.holdings.push(f("nested_repo")),
        Err(NotCopies::Unread) => it.holdings.push(f("build_unread_unknown")),
        Ok(0) => {}
        Ok(n) => it.facts.push(Fact::new("package_copies", &[("n", n.to_string())])),
    }
    match crate::local_files::find(root, rel, &cfg.local_files) {
        None => it.holdings.push(f("build_unread_unknown")),
        Some(v) if v.is_empty() => {}
        Some(v) => it.holdings.push(Fact::new(
            "build_local_files",
            &[("n", v.len().to_string()), ("names", crate::release_files::shown(&v))],
        )),
    }
    it.holdings.extend(crate::release_files::blocker(&root.join(rel)));
}

fn modified(m: &fs::Metadata) -> Option<u64> {
    Some(m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// Newest change in a build folder's upper levels: a build replaces files there.
pub(crate) fn last_used(dir: &Path, depth: u32) -> Option<u64> {
    fn inside(dir: &Path, depth: u32) -> Option<u64> {
        let all = crate::list::list(dir, false);
        all.iter().map(|e| e.modified.max(if e.is_dir && depth > 1 { inside(&dir.join(&e.name), depth - 1) } else { None })).max()?
    }
    let own = fs::symlink_metadata(dir).ok()?;
    modified(&own).max(if depth > 0 && own.is_dir() { inside(dir, depth) } else { None })
}

/// Why the repos inside a build folder can't be told to be only downloads.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotCopies {
    /// One of them may hold someone's commits.
    Repo,
    /// A part couldn't be read: what is in it is unknown.
    Unread,
}

/// The git repos anywhere inside: how many are clean copies a package manager downloaded.
pub(crate) fn package_copies(dir: &Path) -> Result<usize, NotCopies> {
    let mut copies = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|_| NotCopies::Unread)? {
            let e = e.map_err(|_| NotCopies::Unread)?;
            let is_dir = e.file_type().map_err(|_| NotCopies::Unread)?.is_dir();
            if e.file_name() == ".git" {
                if !is_dir || !clean_copy(&d) {
                    return Err(NotCopies::Repo);
                }
                copies += 1;
            } else if is_dir {
                stack.push(e.path());
            }
        }
    }
    Ok(copies)
}

/// A Swift package as its package manager checks it out (`checkouts/<name>`), with nothing in
/// it that its remote doesn't have: no changed or untracked file, no stash, and no commit,
/// not even one only the reflog remembers.
fn clean_copy(repo: &Path) -> bool {
    let no_hook = "core.fsmonitor=false";
    let empty = |args: &[&str]| git::run(repo, args).is_ok_and(|s| s.trim().is_empty());
    repo.parent().and_then(Path::file_name).is_some_and(|n| n == "checkouts")
        && git::run(repo, &["remote"]).is_ok_and(|s| !s.trim().is_empty())
        && empty(&["-c", no_hook, "status", "--porcelain", "--untracked-files=all"])
        && empty(&["rev-list", "-n", "1", "HEAD", "--all", "--reflog", "--not", "--remotes", "--tags"])
}
