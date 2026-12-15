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
    /// Codex's data folder (`~/.codex`). Its `state_<n>.sqlite` lists each thread's folder
    /// and whether it is archived.
    pub codex_dir: Option<PathBuf>,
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
    /// Look for simulators, emulators and VMs at all.
    pub devices: bool,
    /// The command that runs simctl (`xcrun simctl`); None where there is none.
    pub simctl: Option<Vec<String>>,
    /// The Android SDK (`ANDROID_HOME`, else `~/Library/Android/sdk`).
    pub android_sdk: Option<PathBuf>,
    /// Where Android emulators live (`ANDROID_AVD_HOME`, else `~/.android/avd`).
    pub avd_home: Option<PathBuf>,
    /// VM folders, shown with their size and never removed: (tool, folder).
    pub vm_dirs: Vec<(String, PathBuf)>,
    /// Where Android files go when removed: the user's Trash.
    pub trash_dir: Option<PathBuf>,
    /// Git-ignored files that aren't build output are copied out before a worktree is
    /// removed, up to this many bytes. Above it, the worktree is kept.
    pub save_limit_bytes: u64,
    /// Look at build output and caches at all.
    pub caches: bool,
    /// `~/Library/Developer/Xcode`: DerivedData and device support files.
    pub xcode_dir: Option<PathBuf>,
    /// Repos under these folders are checked for build folders. Set from the scan's roots.
    pub build_roots: Vec<PathBuf>,
    /// A repo's build folders are kept if the repo was worked on this recently.
    pub build_stale_days: u32,
    /// Build folders smaller than this aren't listed: there would be hundreds.
    pub min_build_bytes: u64,
    /// Package caches, shown and never removed: (tool, folder, the tool's own command).
    pub cache_dirs: Vec<(String, PathBuf, String)>,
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
            codex_dir: Some(home.join(".codex")),
            agent_dirs: vec![
                ("cursor".into(), home.join(".cursor/worktrees")),
                ("codex".into(), home.join(".codex/worktrees")),
            ],
            recent_days: 7,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
            devices: true,
            simctl: if cfg!(target_os = "macos") {
                Some(vec!["xcrun".into(), "simctl".into()])
            } else {
                None
            },
            android_sdk: Some(
                std::env::var_os("ANDROID_HOME")
                    .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join("Library/Android/sdk")),
            ),
            avd_home: Some(
                std::env::var_os("ANDROID_AVD_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".android/avd")),
            ),
            vm_dirs: vec![
                ("colima".into(), home.join(".colima/_lima/_disks")),
                ("lima".into(), home.join(".lima")),
                (
                    "docker-desktop".into(),
                    home.join("Library/Containers/com.docker.docker/Data/vms"),
                ),
                (
                    "orbstack".into(),
                    home.join("Library/Group Containers/HUAQ24HBR6.dev.orbstack/data"),
                ),
                ("podman".into(), home.join(".local/share/containers/podman/machine")),
                ("parallels".into(), home.join("Parallels")),
                (
                    "utm".into(),
                    home.join("Library/Containers/com.utmapp.UTM/Data/Documents"),
                ),
            ],
            trash_dir: Some(home.join(".Trash")),
            save_limit_bytes: 100 * 1024 * 1024,
            caches: true,
            xcode_dir: Some(home.join("Library/Developer/Xcode")),
            build_roots: vec![],
            build_stale_days: 30,
            min_build_bytes: 20 * 1024 * 1024,
            cache_dirs: [
                ("Homebrew", "Library/Caches/Homebrew", "brew cleanup --prune=all"),
                ("npm", ".npm/_cacache", "npm cache clean --force"),
                ("pnpm", "Library/pnpm/store", "pnpm store prune"),
                ("Yarn", "Library/Caches/Yarn", "yarn cache clean"),
                ("CocoaPods", "Library/Caches/CocoaPods", "pod cache clean --all"),
                ("pip", "Library/Caches/pip", "pip cache purge"),
                ("uv", ".cache/uv", "uv cache prune"),
                ("Go modules", "go/pkg/mod", "go clean -modcache"),
                ("Gradle", ".gradle/caches", ""),
                ("Cargo registry", ".cargo/registry", ""),
            ]
            .iter()
            .map(|(t, p, c)| (t.to_string(), home.join(p), c.to_string()))
            .collect(),
        }
    }

    /// Nothing from the machine: state in `state_dir`, no host data, no agent dirs.
    pub fn isolated(state_dir: PathBuf) -> Self {
        Self {
            state_dir,
            claude_desktop_dir: None,
            claude_sessions_dir: None,
            codex_dir: None,
            agent_dirs: vec![],
            recent_days: 0,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
            devices: false,
            simctl: None,
            android_sdk: None,
            avd_home: None,
            vm_dirs: vec![],
            trash_dir: None,
            save_limit_bytes: 100 * 1024 * 1024,
            caches: false,
            xcode_dir: None,
            build_roots: vec![],
            build_stale_days: 30,
            min_build_bytes: 20 * 1024 * 1024,
            cache_dirs: vec![],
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
