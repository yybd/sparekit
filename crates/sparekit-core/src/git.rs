//! Thin wrapper over the `git` binary. Read-only, except `worktree remove` in remove.rs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn cmd(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(dir)
        // Reading must not rewrite the index: that would change mtimes we judge by.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .stdin(Stdio::null());
    c
}

pub fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = cmd(dir)
        .args(args)
        .output()
        .map_err(|e| format!("can't run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn ok(dir: &Path, args: &[&str]) -> bool {
    cmd(dir)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// `git a… | git b…`, both in `dir`.
pub fn pipe(dir: &Path, a: &[&str], b: &[&str]) -> Result<String, String> {
    let mut first = cmd(dir)
        .args(a)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("can't run git: {e}"))?;
    let stdout = first.stdout.take().ok_or("no stdout")?;
    let out = cmd(dir)
        .args(b)
        .stdin(Stdio::from(stdout))
        .output()
        .map_err(|e| format!("can't run git: {e}"))?;
    let status = first.wait().map_err(|e| e.to_string())?;
    if !status.success() || !out.status.success() {
        return Err(format!("git {} | git {} failed", a.join(" "), b.join(" ")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Clone, Debug, Default)]
pub struct WtEntry {
    pub path: PathBuf,
    pub head: Option<String>,
    /// Short name, without `refs/heads/`.
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    pub locked: Option<String>,
    pub prunable: bool,
}

/// `git worktree list --porcelain -z`. The first entry is the main worktree.
pub fn worktree_list(dir: &Path) -> Result<Vec<WtEntry>, String> {
    let out = run(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let mut list = Vec::new();
    let mut cur: Option<WtEntry> = None;
    for field in out.split('\0') {
        if field.is_empty() {
            if let Some(e) = cur.take() {
                list.push(e);
            }
            continue;
        }
        let (key, val) = field.split_once(' ').unwrap_or((field, ""));
        match key {
            "worktree" => {
                if let Some(e) = cur.take() {
                    list.push(e);
                }
                cur = Some(WtEntry {
                    path: PathBuf::from(val),
                    ..Default::default()
                });
            }
            _ => {
                let Some(e) = cur.as_mut() else { continue };
                match key {
                    "HEAD" => e.head = Some(val.to_string()),
                    "branch" => {
                        e.branch = Some(val.strip_prefix("refs/heads/").unwrap_or(val).to_string())
                    }
                    "detached" => e.detached = true,
                    "bare" => e.bare = true,
                    "locked" => e.locked = Some(val.to_string()),
                    "prunable" => e.prunable = true,
                    _ => {}
                }
            }
        }
    }
    if let Some(e) = cur.take() {
        list.push(e);
    }
    Ok(list)
}
