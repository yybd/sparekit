//! Classifying one worktree: merged, dirty, in use, held, locked — and the verdict.

use crate::config::Config;
use crate::discover::Found;
use crate::git;
use crate::hosts::{self, CwdProc, HostData};
use crate::model::{Fact, Hold, Proc, Worktree};
use crate::util::{id_for, now_secs};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Machine-wide facts gathered once per scan (and again right before each removal).
pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub procs: Result<Vec<CwdProc>, String>,
    /// Every file open on the machine: a program can use a folder it doesn't stand in.
    pub open: Result<Vec<CwdProc>, String>,
    pub hosts: HostData,
    /// What tools sparekit doesn't know say they are using.
    pub claims: crate::claims::Claims,
}

impl<'a> Ctx<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        let _look = hosts::one_look();
        let (procs, open) = if cfg.check_processes {
            (hosts::cwd_processes(), hosts::open_files())
        } else {
            (Ok(Vec::new()), Ok(Vec::new()))
        };
        Self {
            cfg,
            procs,
            open,
            hosts: hosts::load(cfg),
            claims: crate::claims::load(cfg),
        }
    }
}

pub fn classify(ctx: &Ctx, f: &Found) -> Worktree {
    let p = &f.path;
    let mut w = Worktree {
        id: id_for(p),
        path: p.clone(),
        repo: f.repo.clone(),
        source: f.source.clone(),
        branch: f.entry.branch.clone(),
        head: f.entry.head.clone().unwrap_or_default(),
        detached: f.entry.detached,
        locked: f.entry.locked.clone(),
        ..Default::default()
    };

    match git::run(p, &["status", "--porcelain"]) {
        Ok(s) => w.dirty = Some(s.lines().filter(|l| !l.is_empty()).count() as u32),
        Err(e) => w.errors.push(e),
    }

    // `git worktree remove` deletes ignored files too. Build output comes back; a `.env`
    // or a local settings file doesn't. List those so the cost is visible.
    // Unquoted, so that names outside ASCII can be opened.
    let mut build_output = Vec::new();
    // What keeps it for a reason of sparekit's own: something it couldn't check.
    let mut unchecked: Vec<crate::model::Fact> = Vec::new();
    let mut build_rel: Vec<String> = Vec::new();
    let ignored = git::run(p, &["-c", "core.quotePath=false", "status", "--porcelain", "--ignored"]);
    if let Err(e) = &ignored {
        w.errors.push(e.clone());
        unchecked.push(crate::model::Fact::new("wt_ignored_unlisted", &[]));
    }
    if let Ok(out) = ignored {
        for l in out.lines().filter_map(|l| l.strip_prefix("!! ")) {
            let path = l.trim_end_matches('/').trim_matches('"');
            let skip = path
                .split('/')
                .any(|c| crate::size::is_build_dir(c) || c == ".DS_Store");
            if !skip {
                w.ignored_other.push(path.to_string());
            } else if path.rsplit('/').next() == Some(".DS_Store") {
            } else if let Some(name) = crate::release_files::single(p, path) {
                // A package git lists by itself, in a build folder that has tracked files.
                w.release_files.push(name);
            } else if p.join(path).is_dir() {
                build_output.push(p.join(path));
                build_rel.push(path.to_string());
            } else {
                // A file ignored by itself: only a whole ignored folder is taken for
                // build output on its name. This one is copied out like any other.
                w.ignored_other.push(path.to_string());
            }
        }
    }
    let measure_ignored = |w: &mut Worktree| {
        if !w.ignored_other.is_empty() {
            w.ignored_bytes = crate::size::allocated_capped(p, &w.ignored_other, ctx.cfg.save_limit_bytes);
            w.keeps_copy = w.ignored_bytes.is_some();
        }
    };
    measure_ignored(&mut w);

    let refs = default_refs(&f.repo);
    if let Some((merged, how, ahead, into)) = merged(p, &refs) {
        w.merged = Some(merged);
        w.merged_how = how;
        w.ahead = ahead;
        w.default_branch = Some(into);
    }

    match &ctx.procs {
        Ok(procs) => {
            let me = std::process::id() as i32;
            for pr in procs.iter().filter(|pr| pr.cwd.starts_with(p) && pr.pid != me) {
                if !w.in_use.iter().any(|x| x.pid == pr.pid) {
                    let desktop = pr.command.starts_with("disclaim");
                    w.in_use.push(Proc {
                        pid: pr.pid,
                        command: display_command(&pr.command),
                        session: None,
                        kind: if desktop { "desktop-session" } else { "process" }.into(),
                    });
                }
            }
        }
        Err(e) => {
            w.in_use_unknown = true;
            w.errors.push(e.clone());
        }
    }
    match &ctx.open {
        Ok(open) => {
            // Started from a folder in it, or holding a file of it open.
            for pr in open.iter().filter(|pr| pr.cwd.starts_with(p) && !pr.ours()) {
                if !w.in_use.iter().any(|x| x.pid == pr.pid) {
                    w.in_use.push(Proc {
                        pid: pr.pid,
                        command: display_command(&pr.command),
                        session: None,
                        kind: "open-file".into(),
                    });
                }
            }
        }
        Err(_) => w.in_use_unknown = true,
    }
    // sparekit's own server stands where the agent that started it does: name the agent.
    w.in_use.sort_by_key(|x| x.command.starts_with("sparekit"));
    for cp in ctx.hosts.claude_procs.iter().filter(|c| c.cwd.starts_with(p)) {
        match w.in_use.iter_mut().find(|x| x.pid == cp.pid) {
            Some(x) => {
                x.session = cp.name.clone();
                x.kind = "claude-session".into();
            }
            None => w.in_use.push(Proc {
                pid: cp.pid,
                command: "claude".into(),
                session: cp.name.clone(),
                kind: "claude-session".into(),
            }),
        }
    }

    w.last_touched = last_touched(p);
    let lease = ctx.hosts.leases.get(p);
    let mut covered = false;
    // Every open session that names the worktree. Any one of them holds it, and the one
    // that worked last says how quiet it is.
    let mut sessions: Vec<Hold> = Vec::new();
    if let Some(lease) = lease {
        w.source = "claude-desktop".into();
        match &lease.session {
            Some(s) if !s.archived => {
                covered = true;
                w.lease = Some("open".into());
                let title = s.title.clone().unwrap_or_else(|| lease.session_id.clone());
                let days = s.last_activity_ms.map(|ms| days_ago(ms / 1000));
                let ago = days
                    .map(|d| format!(", last active {d} day(s) ago"))
                    .unwrap_or_default();
                sessions.push(Hold {
                    by: "claude-desktop".into(),
                    detail: format!("leased by the open Claude desktop session \"{title}\"{ago}"),
                    session: Some(title),
                    days,
                });
            }
            // An archived session ends its own hold and nothing else: work in the folder
            // since then still counts, by the recency rule below.
            Some(_) => {
                w.lease = Some("archived".into());
                w.notes.push("Its Claude desktop session is archived.".into());
            }
            None if lease.unread => {
                covered = true;
                w.lease = Some("unread".into());
                unchecked.push(crate::model::Fact::new("wt_session_unread", &[]));
            }
            None => w.lease = Some("missing".into()),
        }
        if w.lease.as_deref() == Some("missing") {
            w.notes.push(format!(
                "The Claude desktop app lists a lease by session {}, which sparekit can't find.",
                lease.session_id
            ));
        }
    }
    for th in ctx.hosts.threads.iter().filter(|t| t.cwd.starts_with(p)) {
        covered = true;
        if lease.is_none() && sessions.is_empty() {
            w.source = th.agent.into();
        }
        let days = th.updated_secs.map(days_ago);
        let ago = days.map(|d| format!(", last active {d} day(s) ago")).unwrap_or_default();
        let title = if th.title.is_empty() { "untitled".to_string() } else { th.title.clone() };
        sessions.push(Hold {
            by: th.agent.into(),
            detail: format!("the open {} conversation \"{title}\" works in it{ago}", crate::agents::name(th.agent)),
            session: Some(title),
            days,
        });
    }
    // One whose time can't be read may have worked a moment ago: it is the last, so that an
    // older one beside it doesn't make the worktree look quiet.
    w.held = sessions.into_iter().min_by_key(|h| h.days.unwrap_or(0));
    if !covered && ctx.cfg.recent_days > 0 {
        if let Some(t) = w.last_touched {
            let d = days_ago(t);
            if d < ctx.cfg.recent_days as u64 {
                w.held = Some(Hold {
                    by: "recent".into(),
                    detail: format!(
                        "touched {d} day(s) ago; no host record says whether a session still \
                         uses it, so anything under {} days counts as held",
                        ctx.cfg.recent_days
                    ),
                    session: None,
                    days: Some(d),
                });
            }
        }
    }

    // A record of sessions that is there and couldn't be read may name this worktree.
    unchecked.extend(ctx.hosts.unread.iter().cloned());
    if let Some(k) = crate::settings::kept(ctx.cfg, p) {
        unchecked.push(crate::model::Fact::new("kept_by_you", &[("path", crate::util::tilde(k))]));
    }
    unchecked.extend(ctx.claims.on(p));
    // A build folder is named for what a tool puts in it, and may hold a key or a `.env`
    // someone put there. Reading them all is slow: only when nothing else keeps the worktree.
    if unchecked.is_empty() && !build_rel.is_empty() {
        let mut probe = w.clone();
        verdict(&mut probe, ctx.cfg);
        if probe.removable {
            for d in &build_rel {
                match crate::local_files::find(p, d, &ctx.cfg.local_files) {
                    Some(found) => w.ignored_other.extend(found),
                    None => unchecked.push(crate::model::Fact::new("wt_build_unreadable", &[("dir", d.clone())])),
                }
            }
            measure_ignored(&mut w);
        }
    }
    verdict(&mut w, ctx.cfg);
    // A repo inside a build folder goes for good with the worktree, commits included.
    if w.removable && unchecked.is_empty() {
        for (d, rel) in build_output.iter().zip(&build_rel) {
            if crate::worktree_builds::package_copies(d).is_none() {
                unchecked.push(crate::model::Fact::new("wt_nested_repo", &[("dir", rel.clone())]));
            }
        }
    }
    if !unchecked.is_empty() {
        // The user's own rule first: it is why, whatever else is also true.
        let (mine, rest): (Vec<_>, Vec<_>) = unchecked.iter().partition(|f| f.code == "kept_by_you");
        for f in mine.into_iter().rev() {
            w.blockers.insert(0, f.clone());
        }
        w.blockers.extend(rest.into_iter().cloned());
        w.kept_by = unchecked;
        w.removable = false;
    }
    // Its build folders go with it, and not to the Trash. Reading them all is slow: only
    // when nothing else keeps the worktree.
    if w.removable {
        for d in &build_output {
            match crate::release_files::find(d) {
                Some(n) => w.release_files.extend(n),
                None => w.release_files_unknown = true,
            }
        }
        if !w.release_files.is_empty() {
            w.blockers.push(Fact::new(
                "tree_release",
                &[("n", w.release_files.len().to_string()), ("names", crate::release_files::shown(&w.release_files))],
            ));
        }
        if w.release_files_unknown {
            w.blockers.push(Fact::new("tree_release_unknown", &[]));
        }
        w.removable = w.blockers.is_empty();
    }
    w
}

/// A session quiet this long is said to be quiet, with what would free the worktree. It is
/// held all the same.
const QUIET_DAYS: u64 = 7;

/// Why the worktree stays, as facts: a code and its values, which the page says in any
/// language and `fact_en` says in English.
fn verdict(w: &mut Worktree, cfg: &Config) {
    let save_limit = cfg.save_limit_bytes;
    let mut b = Vec::new();
    match w.dirty {
        None => b.push(Fact::new("tree_dirty_unknown", &[])),
        Some(0) => {}
        Some(n) => b.push(Fact::new("tree_dirty", &[("n", n.to_string())])),
    }
    for p in &w.in_use {
        let code = match p.kind.as_str() {
            "claude-session" => "tree_proc_claude",
            "desktop-session" => "tree_proc_desktop",
            "open-file" => "tree_proc_open",
            _ => "tree_proc",
        };
        let s = p.session.clone().unwrap_or_default();
        b.push(Fact::new(code, &[("cmd", p.command.clone()), ("pid", p.pid.to_string()), ("s", s)]));
    }
    if w.in_use_unknown {
        b.push(Fact::new("tree_procs_unknown", &[]));
    }
    if let Some(h) = &w.held {
        // The desktop app's lease has words of its own; every other agent shares one text.
        let who = if h.by == "claude-desktop" { "desktop" } else { "chat" };
        let s = ("s", h.session.clone().unwrap_or_default());
        let agent = ("agent", crate::agents::name(&h.by).to_string());
        b.push(match h.days {
            d if h.by == "recent" => Fact::new(
                "tree_held_recent",
                &[("d", d.map_or("?".into(), |d| d.to_string())), ("limit", cfg.recent_days.to_string())],
            ),
            Some(d) if d >= QUIET_DAYS => Fact::new(&format!("tree_quiet_{who}"), &[s, agent, ("d", d.to_string())]),
            Some(d) => Fact::new(&format!("tree_held_{who}"), &[s, agent, ("d", d.to_string())]),
            None => Fact::new(&format!("tree_held_{who}_nodays"), &[s, agent]),
        });
    }
    if let Some(r) = &w.locked {
        b.push(if r.is_empty() { Fact::new("tree_locked", &[]) } else { Fact::new("tree_locked_reason", &[("r", r.clone())]) });
    }
    if w.detached && w.merged != Some(true) {
        b.push(Fact::new("tree_detached", &[]));
    }
    if w.head.is_empty() {
        b.push(Fact::new("tree_no_head", &[]));
    }
    match (w.merged, &w.branch) {
        (Some(false), Some(br)) => w.notes.push(format!(
            "Branch {br} has {} commit(s) not in {}. Removing the worktree keeps the branch.",
            w.ahead.unwrap_or(0),
            w.default_branch.as_deref().unwrap_or("the default branch")
        )),
        (None, Some(br)) => w.notes.push(format!(
            "No default branch to compare with. Removing the worktree keeps branch {br}."
        )),
        _ => {}
    }
    if !w.ignored_other.is_empty() {
        let shown: Vec<&str> = w.ignored_other.iter().take(8).map(String::as_str).collect();
        let more = w.ignored_other.len().saturating_sub(shown.len());
        let list = format!(
            "{}{}",
            shown.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        );
        if w.keeps_copy {
            w.notes.push(format!(
                "It has git-ignored files that aren't build output. sparekit copies them out \
                 before removing it, and `sparekit restore` puts them back: {list}"
            ));
        } else {
            b.push(Fact::new(
                "tree_ignored",
                &[
                    ("n", w.ignored_other.len().to_string()),
                    ("limit", format!("{} MB", save_limit / (1024 * 1024))),
                    ("names", list),
                ],
            ));
        }
    }
    w.removable = b.is_empty();
    w.blockers = b;
}

/// The refs "merged" is judged against: the default branch, locally and on origin.
fn default_refs(repo: &Path) -> Vec<String> {
    let origin_head = git::run(
        repo,
        &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .map(|s| s.trim().trim_start_matches("origin/").to_string())
    .filter(|s| !s.is_empty());
    let names: Vec<String> = match origin_head {
        Some(n) => vec![n],
        None => vec!["main".into(), "master".into()],
    };
    for n in names {
        let mut refs = Vec::new();
        if git::ok(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{n}")]) {
            refs.push(n.clone());
        }
        if git::ok(
            repo,
            &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{n}")],
        ) {
            refs.push(format!("origin/{n}"));
        }
        if !refs.is_empty() {
            return refs;
        }
    }
    Vec::new()
}

/// (merged, how, commits ahead, the ref it was judged against)
fn merged(
    p: &Path,
    refs: &[String],
) -> Option<(bool, Option<String>, Option<u32>, String)> {
    if refs.is_empty() {
        return None;
    }
    let mut best: Option<(u32, &String)> = None;
    for r in refs {
        let range = format!("{r}..HEAD");
        let Ok(n) = git::run(p, &["rev-list", "--count", &range]) else { continue };
        let n: u32 = n.trim().parse().unwrap_or(u32::MAX);
        if n == 0 {
            return Some((true, Some("ancestor".into()), Some(0), r.clone()));
        }
        if best.is_none_or(|(b, _)| n < b) {
            best = Some((n, r));
        }
    }
    for r in refs {
        if let Ok(out) = git::run(p, &["cherry", r, "HEAD"]) {
            let lines: Vec<&str> = out.lines().filter(|l| !l.is_empty()).collect();
            if !lines.is_empty() && lines.iter().all(|l| l.starts_with('-')) {
                return Some((true, Some("cherry-picked".into()), Some(0), r.clone()));
            }
        }
    }
    for r in refs {
        match squash_merged(p, r) {
            Some(how) => return Some((true, Some(how.into()), Some(0), r.clone())),
            None => continue,
        }
    }
    let (n, r) = best?;
    Some((false, None, Some(n), r.clone()))
}

/// Whether the whole branch landed on `r` as one commit: the patch-id of the branch's
/// combined diff matches the patch-id of some commit on `r` since they forked.
/// Read-only: nothing is written to the repo.
fn squash_merged(p: &Path, r: &str) -> Option<&'static str> {
    let mb = git::run(p, &["merge-base", r, "HEAD"]).ok()?;
    let mb = mb.trim();
    let own = git::pipe(
        p,
        &["diff", "--no-ext-diff", "--no-color", "--binary", mb, "HEAD"],
        &["patch-id", "--stable"],
    )
    .ok()?;
    let Some(own) = own.split_whitespace().next() else {
        return Some("empty-diff"); // The branch changes nothing in the end.
    };
    let range = format!("{mb}..{r}");
    let theirs = git::pipe(
        p,
        &["log", "--no-ext-diff", "--no-color", "--binary", "-p", "-n", "2000", &range],
        &["patch-id", "--stable"],
    )
    .ok()?;
    theirs
        .lines()
        .any(|l| l.split_whitespace().next() == Some(own))
        .then_some("squash")
}

fn last_touched(p: &Path) -> Option<u64> {
    let gitdir = git::run(p, &["rev-parse", "--absolute-git-dir"])
        .ok()
        .map(|s| std::path::PathBuf::from(s.trim()));
    let mut paths = vec![p.to_path_buf()];
    if let Some(g) = gitdir {
        paths.extend([g.join("index"), g.join("HEAD"), g.join("logs/HEAD")]);
    }
    paths
        .iter()
        .filter_map(|x| fs::metadata(x).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .max()
}

fn days_ago(secs: u64) -> u64 {
    now_secs().saturating_sub(secs) / 86_400
}

/// The Claude desktop app starts each Claude Code session through a helper named
/// `disclaimer`; say what it is.
fn display_command(c: &str) -> String {
    if c.starts_with("disclaim") {
        "a Claude Code session of the desktop app".into()
    } else {
        c.to_string()
    }
}
