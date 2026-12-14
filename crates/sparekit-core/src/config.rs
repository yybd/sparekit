use std::path::PathBuf;

/// Where sparekit looks and how cautious it is. Every path is explicit so tests can
/// point all of it at a temp dir and never read the real machine's state.
#[derive(Clone, Debug)]
pub struct Config {
    /// `last-scan.json`, `log.jsonl` and `lock` live here.
    pub state_dir: PathBuf,
    /// The Claude desktop app's data folder. Its `git-worktrees.json` says which
    /// session leases which worktree.
    pub claude_desktop_dir: Option<PathBuf>,
    /// `~/.claude/sessions`: one file per running Claude Code process, with its cwd.
    pub claude_sessions_dir: Option<PathBuf>,
    /// Folders where agents keep worktrees outside the repo (Cursor, Codex).
    pub agent_dirs: Vec<(String, PathBuf)>,
    /// A worktree no host record covers counts as held if it was touched this recently.
    /// 0 turns the rule off (tests only).
    pub recent_days: u32,
    /// Measure allocated size. Off for rechecks, where size doesn't matter.
    pub measure_size: bool,
    /// A remove refuses ids from a scan older than this.
    pub max_scan_age_secs: u64,
    /// Whether to look for processes working inside a worktree (`lsof`). Never off
    /// outside tests: without it nothing is removable.
    pub check_processes: bool,
}

impl Config {
    /// The real machine: state in Application Support, host data from the usual places.
    pub fn from_env() -> Self {
        let home = home();
        let state_dir = std::env::var_os("SPAREKIT_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| default_state_dir(&home));
        Self {
            state_dir,
            claude_desktop_dir: Some(home.join("Library/Application Support/Claude")),
            claude_sessions_dir: Some(home.join(".claude/sessions")),
            agent_dirs: vec![
                ("cursor".into(), home.join(".cursor/worktrees")),
                ("codex".into(), home.join(".codex/worktrees")),
            ],
            recent_days: 7,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
        }
    }

    /// Nothing from the machine: state in `state_dir`, no host data, no agent dirs.
    pub fn isolated(state_dir: PathBuf) -> Self {
        Self {
            state_dir,
            claude_desktop_dir: None,
            claude_sessions_dir: None,
            agent_dirs: vec![],
            recent_days: 0,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
        }
    }

    /// Roots scanned when the user names none: the common code folders that exist.
    pub fn default_roots() -> Vec<PathBuf> {
        let home = home();
        ["Developer", "Projects", "code", "src"]
            .iter()
            .map(|d| home.join(d))
            .filter(|p| p.is_dir())
            .collect()
    }
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

#[cfg(target_os = "macos")]
fn default_state_dir(home: &std::path::Path) -> PathBuf {
    home.join("Library/Application Support/sparekit")
}

#[cfg(not(target_os = "macos"))]
fn default_state_dir(home: &std::path::Path) -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/state"))
        .join("sparekit")
}
