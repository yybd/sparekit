//! Build output and caches: Xcode's DerivedData and device support files, the build
//! folders of repos nobody has touched for a while, and package caches. Package caches are
//! shown with the command their own tool offers, and never removed by sparekit.

use crate::config::Config;
use crate::discover::{walk, ROOT_DEPTH};
use crate::git;
use crate::hosts::CwdProc;
use crate::model::{AgentDir, CacheScope, Fact, Item};
use crate::size::{is_build_dir, BUILD_DIRS};
use crate::util::{canon, id_for, newest_mtime};
use std::fs;
use std::path::{Path, PathBuf};

/// How deep inside a repo build folders are looked for (monorepo packages).
pub(crate) const BUILD_DEPTH: u32 = 4;

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

pub(crate) fn item(kind: &str, path: &Path) -> Item {
    Item {
        id: id_for(Path::new(&format!("{kind}:{}", path.display()))),
        kind: kind.into(),
        key: path.to_string_lossy().into_owned(),
        path: Some(path.to_path_buf()),
        ..Default::default()
    }
}

pub(crate) fn days(now: u64, t: u64) -> u64 {
    now.saturating_sub(t) / 86_400
}

pub(crate) fn recent(now: u64, last: Option<u64>, limit: u32, code: &str) -> Option<Fact> {
    let d = days(now, last?);
    (limit > 0 && d < limit as u64)
        .then(|| Fact::new(code, &[("days", d.to_string()), ("limit", limit.to_string())]))
}

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub now: u64,
    /// Processes and their working folders, for build folders.
    pub cwd: Result<Vec<CwdProc>, String>,
}

/// Everything this module finds: (item, folder to measure).
pub fn discover(ctx: &Ctx, scope: &mut CacheScope) -> Vec<(Item, Option<PathBuf>)> {
    let cfg = ctx.cfg;
    let mut out = Vec::new();
    scope.state = "read".into();
    scope.xcode_dir = cfg.xcode_dir.clone();
    scope.xcode_found = cfg.xcode_dir.as_ref().is_some_and(|d| d.is_dir());
    if let Some(x) = cfg.xcode_dir.as_ref().filter(|d| d.is_dir()) {
        out.extend(derived_data(ctx, &x.join("DerivedData")));
        out.extend(device_support(ctx, x));
    }
    scope.build_roots = cfg.build_roots.clone();
    scope.build_stale_days = cfg.build_stale_days;
    scope.worktree_build_days = cfg.worktree_build_days;
    scope.min_build_bytes = cfg.min_build_bytes;
    let repos = repos(cfg);
    scope.repos_checked = repos.len();
    for repo in &repos {
        // A repo worked on recently keeps its build folders (`build_item` says so), but they
        // are listed with their size: they are often the largest thing on the disk.
        if recent(ctx.now, repo_touched(repo), cfg.build_stale_days, "repo_recent").is_some() {
            scope.repos_recent += 1;
        }
        let mut dirs = Vec::new();
        build_dirs(repo, BUILD_DEPTH, &mut dirs);
        for d in dirs {
            out.push((build_item(ctx, repo, &d), Some(d)));
        }
    }
    out.extend(crate::tools::discover(ctx, &repos, scope));
    for (tool, dir, cmd) in &cfg.cache_dirs {
        scope.cache_dirs.push(AgentDir { name: tool.clone(), path: dir.clone(), found: dir.is_dir() });
        if dir.is_dir() {
            out.push((cache_item(tool, dir, cmd), Some(dir.clone())));
        }
    }
    out
}

fn repos(cfg: &Config) -> Vec<PathBuf> {
    let mut repos = Vec::new();
    let mut linked = Vec::new();
    for r in &cfg.build_roots {
        walk(&canon(r), ROOT_DEPTH, &mut repos, &mut linked);
    }
    repos.sort();
    repos.dedup();
    repos
}

/// The item for this id as it is now, found without walking everything again.
pub fn find(ctx: &Ctx, old: &Item) -> Option<Item> {
    let p = old.path.as_ref()?;
    match old.kind.as_str() {
        "build-dir" => {
            if !p.is_dir() {
                return None;
            }
            let top = git::run(p.parent()?, &["rev-parse", "--show-toplevel"]).ok()?;
            Some(build_item(ctx, &canon(Path::new(top.trim())), p))
        }
        "xcode-derived" => derived_data(ctx, p.parent()?).into_iter().map(|(i, _)| i).find(|i| i.id == old.id),
        "xcode-device-support" => {
            let x = ctx.cfg.xcode_dir.as_ref()?;
            device_support(ctx, x).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
        }
        // Whether a project needs a version is read again from every repo.
        "android-ndk" | "playwright-browser" | "rust-toolchain" => {
            let mut scope = CacheScope::default();
            crate::tools::discover(ctx, &repos(ctx.cfg), &mut scope).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
        }
        _ => None,
    }
}

// ---------- Xcode ----------

fn derived_data(ctx: &Ctx, dir: &Path) -> Vec<(Item, Option<PathBuf>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let n = e.file_name().to_string_lossy().into_owned();
        let mut it = item("xcode-derived", &p);
        let ws = workspace_path(&p.join("info.plist"));
        it.name = match &ws {
            Some(w) => Path::new(w).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or(n.clone()),
            None => n.trim_end_matches(".noindex").to_string(),
        };
        let last = newest_mtime(
            [p.clone(), p.join("info.plist"), p.join("Logs/Build"), p.join("Index.noindex"), p.join("Build/Products")]
                .iter()
                .map(PathBuf::as_path),
        );
        it.last_used = last;
        it.fingerprint = format!("{:?}", last);
        if let Some(b) = recent(ctx.now, last, ctx.cfg.recent_days, "recent") {
            it.blockers.push(b);
        }
        match &ws {
            Some(w) if Path::new(w).exists() => it.facts.push(Fact::new("derived_workspace", &[("path", crate::util::tilde(Path::new(w)))])),
            Some(w) => it.facts.push(Fact::new("derived_orphan", &[("path", crate::util::tilde(Path::new(w)))])),
            None => it.facts.push(f("derived_shared")),
        }
        it.loses.push(f("derived_data"));
        it.comes_back = f("cb_derived");
        trash(ctx.cfg, &mut it);
        out.push((it, Some(p)));
    }
    out
}

/// `WorkspacePath` from DerivedData's `info.plist`, with the system's plutil.
fn workspace_path(plist: &Path) -> Option<String> {
    if !plist.is_file() {
        return None;
    }
    let out = std::process::Command::new("plutil")
        .args(["-extract", "WorkspacePath", "raw", "-o", "-"])
        .arg(plist)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

fn device_support(ctx: &Ctx, xcode: &Path) -> Vec<(Item, Option<PathBuf>)> {
    let mut out = Vec::new();
    for platform in ["iOS", "watchOS", "tvOS", "visionOS", "xrOS"] {
        let dir = xcode.join(format!("{platform} DeviceSupport"));
        let mut found: Vec<(PathBuf, String, Option<u64>)> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| {
                let p = e.path();
                let last = newest_mtime([p.as_path()]);
                (p, e.file_name().to_string_lossy().into_owned(), last)
            })
            .collect();
        // The one copied last is the one the connected device needs: keep it.
        let newest = found.iter().max_by_key(|x| x.2).map(|x| x.0.clone());
        found.sort_by(|a, b| a.1.cmp(&b.1));
        for (p, n, last) in found {
            let mut it = item("xcode-device-support", &p);
            it.name = format!("{platform} {n}");
            it.last_used = last;
            it.fingerprint = format!("{:?}", last);
            if Some(&p) == newest.as_ref() {
                it.blockers.push(Fact::new("newest_support", &[("platform", platform.to_string())]));
            }
            if let Some(b) = recent(ctx.now, last, ctx.cfg.recent_days, "recent") {
                it.blockers.push(b);
            }
            it.loses.push(f("downloaded_only"));
            it.comes_back = f("cb_device_support");
            trash(ctx.cfg, &mut it);
            out.push((it, Some(p)));
        }
    }
    out
}

// ---------- Build folders ----------

/// Build folders inside `dir`, not crossing into nested repos or worktrees, and not
/// looking inside a build folder once found.
pub(crate) fn build_dirs(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if is_build_dir(&name) {
            out.push(p);
            continue;
        }
        if depth == 0 || name.starts_with('.') || fs::symlink_metadata(p.join(".git")).is_ok() {
            continue;
        }
        build_dirs(&p, depth - 1, out);
    }
}

/// When the repo was last worked on: its index, HEAD and HEAD reflog.
fn repo_touched(repo: &Path) -> Option<u64> {
    let g = repo.join(".git");
    newest_mtime([g.join("index"), g.join("HEAD"), g.join("logs/HEAD")].iter().map(PathBuf::as_path))
}

pub fn build_item(ctx: &Ctx, repo: &Path, dir: &Path) -> Item {
    let mut it = item("build-dir", dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rel = dir.strip_prefix(repo).map(|r| r.to_string_lossy().into_owned()).unwrap_or(name.clone());
    let repo_name = repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    it.name = format!("{repo_name}/{rel}");
    let touched = repo_touched(repo);
    let own = newest_mtime([dir]);
    let last = touched.max(own);
    it.last_used = last;
    it.fingerprint = format!("{:?}", last);

    if let Some(b) = recent(ctx.now, last, ctx.cfg.build_stale_days, "repo_recent") {
        it.blockers.push(b);
    }
    match &ctx.cwd {
        Ok(procs) => {
            let me = std::process::id() as i32;
            if let Some(p) = procs.iter().find(|p| p.cwd.starts_with(repo) && p.pid != me) {
                it.blockers.push(Fact::new("procs_in_repo", &[("pid", p.pid.to_string()), ("command", p.command.clone())]));
            }
        }
        Err(_) => it.blockers.push(f("procs_unknown_repo")),
    }
    build_output_checks(repo, &rel, &mut it);
    // It reads the whole folder: last, and only when it could change the answer.
    if it.blockers.is_empty() {
        it.blockers.extend(crate::release_files::blocker(dir));
    }
    it.facts.push(Fact::new("build_repo", &[("repo", crate::util::tilde(repo))]));
    it.loses.push(Fact::new("build_output", &[("name", name.clone())]));
    let how = BUILD_DIRS.iter().find(|(n, _)| *n == name).map(|(_, h)| h.to_string()).unwrap_or_default();
    it.comes_back = Fact::new("cb_build", &[("name", name), ("how", how)]);
    trash(ctx.cfg, &mut it);
    it
}

/// Only what git ignores and doesn't track is build output.
pub(crate) fn build_output_checks(repo: &Path, rel: &str, it: &mut Item) {
    if !git::ok(repo, &["check-ignore", "-q", &format!("{rel}/")]) {
        it.blockers.push(f("not_ignored"));
    }
    match git::run(repo, &["ls-files", "--", rel]) {
        Ok(s) if s.trim().is_empty() => {}
        Ok(_) => it.blockers.push(f("tracked_files")),
        Err(_) => it.blockers.push(f("not_ignored")),
    }
}

// ---------- Package caches ----------

fn cache_item(tool: &str, dir: &Path, cmd: &str) -> Item {
    let mut it = item("cache", dir);
    it.name = tool.to_string();
    it.method = "none".into();
    it.blockers.push(Fact::new("cache_report_only", &[("tool", tool.to_string())]));
    it.loses.push(f("cache_downloads"));
    it.comes_back = f("cb_cache");
    it.facts.push(if cmd.is_empty() {
        f("cache_nocmd")
    } else {
        Fact::new("cache_cmd", &[("cmd", cmd.to_string())])
    });
    it
}

pub(crate) fn trash(cfg: &Config, it: &mut Item) {
    it.method = "trash".into();
    it.facts.push(f("trash_note"));
    if !cfg.trash_dir.as_ref().is_some_and(|d| d.is_dir()) {
        it.blockers.push(f("no_trash"));
    }
}
