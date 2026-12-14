//! Finding worktrees: repos under the scan roots, and the agents' own worktree folders.

use crate::config::Config;
use crate::git::{self, WtEntry};
use crate::util::canon;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Folders never worth walking into to look for repos.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    "DerivedData",
    "Pods",
    "venv",
    "vendor",
    "Library",
];
const ROOT_DEPTH: u32 = 6;
const AGENT_DEPTH: u32 = 3;

#[derive(Clone, Debug)]
pub struct Found {
    /// Canonical.
    pub path: PathBuf,
    /// Canonical main worktree.
    pub repo: PathBuf,
    pub entry: WtEntry,
    pub source: String,
}

pub fn discover(cfg: &Config, roots: &[PathBuf]) -> (Vec<Found>, Vec<String>) {
    let mut notes = Vec::new();
    let roots: Vec<PathBuf> = roots.iter().map(|r| canon(r)).collect();
    let agents: Vec<(String, PathBuf)> = cfg
        .agent_dirs
        .iter()
        .filter(|(_, d)| d.is_dir())
        .map(|(n, d)| (n.clone(), canon(d)))
        .collect();

    // Candidates: folders with a `.git` dir (repos) first, then with a `.git` file
    // (linked worktrees, submodules), so a repo's own list covers its worktrees.
    let mut repos = Vec::new();
    let mut linked = Vec::new();
    for r in &roots {
        walk(r, ROOT_DEPTH, &mut repos, &mut linked);
    }
    let mut agent_linked = Vec::new();
    for (_, d) in &agents {
        walk(d, AGENT_DEPTH, &mut repos, &mut agent_linked);
    }

    let mut seen_repos: HashSet<PathBuf> = HashSet::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut found = Vec::new();
    let mut prunable = 0usize;
    let agent_set: HashSet<PathBuf> = agent_linked.iter().map(|p| canon(p)).collect();

    let candidates = repos.iter().chain(linked.iter()).chain(agent_linked.iter());
    for cand in candidates {
        let cand = canon(cand);
        if seen_paths.contains(&cand) {
            continue;
        }
        let list = match git::worktree_list(&cand) {
            Ok(l) if !l.is_empty() => l,
            Ok(_) => continue,
            Err(e) => {
                notes.push(format!("{}: {e}", cand.display()));
                continue;
            }
        };
        let repo = canon(&list[0].path);
        seen_paths.insert(repo.clone());
        if !seen_repos.insert(repo.clone()) {
            continue;
        }
        for e in list.into_iter().skip(1) {
            if e.prunable || !e.path.exists() {
                prunable += 1;
                continue;
            }
            let path = canon(&e.path);
            seen_paths.insert(path.clone());
            let agent = agents.iter().find(|(_, d)| path.starts_with(d));
            let wanted = roots.iter().any(|r| path.starts_with(r))
                || agent.is_some()
                || agent_set.contains(&path);
            if !wanted {
                continue;
            }
            let source = match agent {
                Some((name, _)) => name.clone(),
                None if path.to_string_lossy().contains("/.claude/worktrees/") => "claude".into(),
                None => "git".into(),
            };
            found.push(Found {
                path,
                repo: repo.clone(),
                entry: e,
                source,
            });
        }
    }
    if prunable > 0 {
        notes.push(format!(
            "{prunable} worktree record(s) point at folders that no longer exist \
             (`git worktree prune` cleans them; they take no space)."
        ));
    }
    (found, notes)
}

fn walk(dir: &Path, depth: u32, repos: &mut Vec<PathBuf>, linked: &mut Vec<PathBuf>) {
    if let Ok(m) = fs::symlink_metadata(dir.join(".git")) {
        if m.is_dir() {
            repos.push(dir.to_path_buf());
        } else if m.is_file() {
            linked.push(dir.to_path_buf());
            return; // A linked worktree: its contents are the repo's, not new repos.
        }
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() {
            continue; // Symlinks aren't followed.
        }
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
            continue;
        }
        walk(&e.path(), depth - 1, repos, linked);
    }
}

/// The worktree at `path`, as its repo lists it now. Used to recheck before removing.
pub fn find_one(path: &Path) -> Result<Found, String> {
    if !path.exists() {
        return Err("the folder no longer exists".into());
    }
    let list = git::worktree_list(path)?;
    let path = canon(path);
    let repo = canon(&list.first().ok_or("git lists no worktrees")?.path);
    if repo == path {
        return Err("it is the repo's main worktree, which sparekit never removes".into());
    }
    let entry = list
        .into_iter()
        .skip(1)
        .find(|e| canon(&e.path) == path)
        .ok_or("git no longer lists it as a worktree")?;
    let source = if path.to_string_lossy().contains("/.claude/worktrees/") {
        "claude"
    } else {
        "git"
    };
    Ok(Found {
        path,
        repo,
        entry,
        source: source.into(),
    })
}
