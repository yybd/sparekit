use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A process whose working directory is inside a worktree.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Proc {
    pub pid: i32,
    pub command: String,
    /// The Claude Code session name, when the process is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// Why a worktree counts as held by an agent session even though no process is in it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Hold {
    /// `claude-desktop` (a lease in the app's own registry) or `recent` (the fallback rule).
    pub by: String,
    pub detail: String,
}

/// One part of a worktree's size, and what it costs to get it back after removal.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    /// A build folder's name (node_modules, target, …), or "other files".
    pub name: String,
    pub bytes: u64,
    /// How it comes back, in plain words.
    pub comes_back: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Worktree {
    pub id: String,
    pub path: PathBuf,
    /// The main worktree of the repo this one belongs to.
    pub repo: PathBuf,
    /// Who made it, as far as sparekit can tell: claude-desktop, claude, cursor, codex, git.
    pub source: String,
    pub branch: Option<String>,
    pub head: String,
    pub detached: bool,
    /// The ref "merged" was judged against, e.g. `main` or `origin/main`.
    pub default_branch: Option<String>,
    /// None when there was nothing to compare with.
    pub merged: Option<bool>,
    /// ancestor, cherry-picked, squash or empty-diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_how: Option<String>,
    /// Commits on HEAD that aren't on the default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    /// Changed or untracked entries (`git status --porcelain`); None when it couldn't be read.
    pub dirty: Option<u32>,
    pub in_use: Vec<Proc>,
    /// True when processes couldn't be checked: then nothing is removable.
    #[serde(default)]
    pub in_use_unknown: bool,
    pub held: Option<Hold>,
    pub locked: Option<String>,
    /// Latest of: worktree folder, its index, HEAD and HEAD reflog (unix seconds).
    pub last_touched: Option<u64>,
    /// Allocated bytes. Hard links inside the worktree count once; blocks shared with
    /// other worktrees (pnpm, APFS clones) count again in each.
    pub size_bytes: Option<u64>,
    /// What the size is made of, largest first.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Git-ignored files that aren't build output (`.env`, local settings): removal deletes
    /// them too, and nothing brings them back.
    #[serde(default)]
    pub ignored_other: Vec<String>,
    pub removable: bool,
    /// Why it isn't removable. Empty when it is.
    pub blockers: Vec<String>,
    /// What's worth knowing even when it is removable.
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Totals {
    pub count: usize,
    pub removable_count: usize,
    pub removable_bytes: u64,
    pub blocked_count: usize,
    pub blocked_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScanReport {
    pub version: u32,
    pub scanned_at: u64,
    pub scanned_at_iso: String,
    pub roots: Vec<PathBuf>,
    pub recent_days: u32,
    pub worktrees: Vec<Worktree>,
    pub totals: Totals,
    /// What was searched and which records were read, in plain words.
    #[serde(default)]
    pub sources: Vec<String>,
    pub notes: Vec<String>,
}
