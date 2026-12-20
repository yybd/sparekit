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
    /// Where each agent that lists its conversations keeps its data, by the agent's id
    /// (`agents`). One that is there and can't be read keeps every worktree.
    pub chat_dirs: Vec<(String, PathBuf)>,
    pub agent_dirs: Vec<(String, PathBuf)>,
    /// A worktree no host record covers counts as held if it was touched this recently, and
    /// so does a scratch folder. 0 turns the rule off (tests only).
    pub recent_days: u32,
    /// The same for simulators, their runtimes and Android emulators.
    pub device_days: u32,
    /// The same for DerivedData, device support and versions of tools.
    pub tool_days: u32,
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
    /// sparekit's own holding folder, on a machine with no trash: what is removed waits
    /// there for `hold_days`, and is then deleted.
    pub own_trash_dir: Option<PathBuf>,
    pub hold_days: u32,
    /// On Linux: ask in a dialog on an X11 screen too, where another program of the user
    /// could press its button. Off, a dialog is shown under Wayland only.
    pub dialog_on_x11: bool,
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
    /// The build folders of a worktree that stays are kept until nobody has worked in it, and
    /// its session has been quiet, for this long. Only the user's settings file changes it.
    pub worktree_build_days: u32,
    /// Build folders smaller than this aren't listed: there would be hundreds.
    pub min_build_bytes: u64,
    /// Package caches, shown and never removed: (tool, folder, the tool's own command).
    pub cache_dirs: Vec<(String, PathBuf, String)>,
    /// Playwright's browsers (`PLAYWRIGHT_BROWSERS_PATH`, else `~/Library/Caches/ms-playwright`).
    pub playwright_dir: Option<PathBuf>,
    /// `RUSTUP_HOME`, else `~/.rustup`.
    pub rustup_home: Option<PathBuf>,
    /// `~/.gradle/wrapper/dists`.
    pub gradle_dists: Option<PathBuf>,
    /// Where Node managers keep versions: (tool, folder). The tool's name picks the layout.
    pub node_dirs: Vec<(String, PathBuf)>,
    /// Claude Code's versions, and the link in the user's bin folder that names the one used.
    pub claude_versions: Option<PathBuf>,
    pub claude_bin: Option<PathBuf>,
    /// Shown only.
    pub pyenv_versions: Option<PathBuf>,
    pub ios_backups: Option<PathBuf>,
    /// The command that runs rustup; None where there is none.
    pub rustup: Option<Vec<String>>,
    /// Look for forgotten processes.
    pub processes: bool,
    /// A process is kept until it has run this long.
    pub min_process_hours: u64,
    /// A session is kept until it has been quiet this long.
    pub session_quiet_hours: u64,
    /// Look at local AI models and agents' data at all.
    pub ai: bool,
    /// Folders of downloaded models: (tool, folder). The tool's name picks the layout.
    pub model_dirs: Vec<(String, PathBuf)>,
    /// Agents' data, shown and never removed: (tool, folder, chats | app | ollama).
    pub ai_data: Vec<(String, PathBuf, String)>,
    /// Where agents keep a scratch folder per session: (agent, folder).
    pub agent_temp_dirs: Vec<(String, PathBuf)>,
    /// A downloaded model is kept this long after its files were last read. Longer than
    /// `tool_days`: a tool can be set up to use a model and not touch it for weeks.
    pub model_idle_days: u32,
    /// From the user's settings: paths that are never offered, whatever else says.
    pub keep: Vec<PathBuf>,
    /// From the settings: more names of files in build folders that no build makes.
    pub local_files: Vec<String>,
    /// From the settings: the folders to scan when none is named.
    pub roots: Vec<PathBuf>,
    /// From the settings: the parts of the scan that are off.
    pub skipped: Vec<String>,
    /// From the settings: the kinds the user turned off, by their ids.
    pub skip_kinds: Vec<String>,
    /// Every threshold as it stands, with its default.
    pub rules: Vec<crate::settings::Rule>,
    /// Why the settings couldn't be read. While set, nothing is removed.
    pub settings_error: Option<String>,
    /// Why sparekit only looks on this machine, and removes, stops and brings back nothing:
    /// its system is one it wasn't tried on yet. None where everything is allowed.
    pub only_looks: Option<String>,
    /// The kinds this system's sparekit removes or stops. Empty: all of them.
    pub only_kinds: Vec<String>,
    /// Made by `from_env`: a long-running program reads the settings again with `current`.
    pub live: bool,
}

impl Config {
    /// Read this agent's list of conversations from `dir`.
    pub fn chat_dir(&mut self, agent: &str, dir: PathBuf) {
        self.chat_dirs.retain(|(a, _)| a != agent);
        self.chat_dirs.push((agent.into(), dir));
    }

    /// The real machine: state in Application Support, host data from the usual places.
    pub fn from_env() -> Self {
        let home = home();
        let state_dir = std::env::var_os("SPAREKIT_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::platform::state_dir(&home));
        let place = |p: &str| crate::platform::place(&home, p);
        let own = crate::platform::places(&home);
        let mut cfg = Self {
            state_dir,
            claude_desktop_dir: Some(place("{app}/Claude")),
            claude_sessions_dir: Some(crate::holders::claude::config_dir(&home).join("sessions")),
            chat_dirs: crate::holders::chat_dirs(&home),
            agent_dirs: crate::holders::worktree_dirs(&home),
            recent_days: 7,
            device_days: 7,
            tool_days: 7,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
            devices: true,
            simctl: own.simctl,
            android_sdk: Some(
                std::env::var_os("ANDROID_HOME")
                    .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
                    .map(PathBuf::from)
                    .unwrap_or(own.android_sdk),
            ),
            avd_home: Some(
                std::env::var_os("ANDROID_AVD_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".android/avd")),
            ),
            vm_dirs: [("colima", ".colima/_lima/_disks"), ("lima", ".lima"), ("podman", ".local/share/containers/podman/machine")]
                .iter()
                .map(|(n, p)| (n.to_string(), home.join(p)))
                .chain(own.vm_dirs)
                .collect(),
            own_trash_dir: (!own.trash.as_ref().is_some_and(|d| d.is_dir())).then(|| place("{data}/sparekit/held")),
            trash_dir: own.trash,
            hold_days: 30,
            dialog_on_x11: true,
            save_limit_bytes: 100 * 1024 * 1024,
            caches: true,
            xcode_dir: own.xcode,
            build_roots: vec![],
            build_stale_days: 30,
            worktree_build_days: 7,
            min_build_bytes: 20 * 1024 * 1024,
            cache_dirs: [
                ("Homebrew", "{caches}/Homebrew", "brew cleanup --prune=all"),
                ("npm", ".npm/_cacache", "npm cache clean --force"),
                ("pnpm", "{data}/pnpm/store", "pnpm store prune"),
                ("pip", "{caches}/pip", "pip cache purge"),
                ("uv", ".cache/uv", "uv cache prune"),
                ("Go modules", "go/pkg/mod", "go clean -modcache"),
                ("Gradle", ".gradle/caches", ""),
                ("Cargo registry", ".cargo/registry", ""),
                ("Go build", "{caches}/go-build", "go clean -cache"),
                ("Maven", ".m2/repository", ""),
                ("Bun", ".bun/install/cache", "bun pm cache rm"),
                ("JetBrains", "{caches}/JetBrains", ""),
                ("Cypress", "{caches}/Cypress", "npx cypress cache prune"),
                ("Puppeteer", ".cache/puppeteer", "npx @puppeteer/browsers clear"),
                ("Bazel", "{caches}/bazel", ""),
                ("Hugging Face datasets", ".cache/huggingface/datasets", ""),
                ("Hugging Face chunks", ".cache/huggingface/xet", ""),
            ]
            .iter()
            .chain(own.cache_dirs.iter())
            .map(|(t, p, c)| (t.to_string(), place(p), c.to_string()))
            .collect(),
            playwright_dir: Some(env_dir("PLAYWRIGHT_BROWSERS_PATH").unwrap_or_else(|| place("{caches}/ms-playwright"))),
            rustup_home: Some(env_dir("RUSTUP_HOME").unwrap_or_else(|| home.join(".rustup"))),
            gradle_dists: Some(env_dir("GRADLE_USER_HOME").unwrap_or_else(|| home.join(".gradle")).join("wrapper/dists")),
            node_dirs: vec![
                ("nvm".into(), env_dir("NVM_DIR").unwrap_or_else(|| home.join(".nvm")).join("versions/node")),
                ("fnm".into(), env_dir("FNM_DIR").unwrap_or_else(|| home.join(".local/share/fnm")).join("node-versions")),
                ("fnm".into(), place("{app}/fnm/node-versions")),
            ],
            claude_versions: Some(home.join(".local/share/claude/versions")),
            claude_bin: Some(home.join(".local/bin/claude")),
            pyenv_versions: Some(env_dir("PYENV_ROOT").unwrap_or_else(|| home.join(".pyenv")).join("versions")),
            ios_backups: own.ios_backups,
            rustup: std::iter::once(home.join(".cargo/bin/rustup"))
                .chain(own.rustup)
                .find(|p| p.is_file())
                .map(|p| vec![p.to_string_lossy().into_owned()]),
            processes: true,
            min_process_hours: 24,
            session_quiet_hours: 24,
            ai: true,
            model_dirs: vec![
                (
                    "Hugging Face".into(),
                    env_dir("HF_HUB_CACHE")
                        .or_else(|| env_dir("HF_HOME").map(|d| d.join("hub")))
                        .unwrap_or_else(|| home.join(".cache/huggingface/hub")),
                ),
                ("LM Studio".into(), home.join(".lmstudio/models")),
                ("Whisper".into(), home.join(".cache/whisper")),
            ],
            ai_data: crate::holders::data(&home)
                .into_iter()
                .chain(
                    [
                        ("AnythingLLM", "{app}/anythingllm-desktop/storage", "app"),
                        ("Ollama", ".ollama/models", "ollama"),
                    ]
                    .iter()
                    .map(|(t, p, w)| (t.to_string(), place(p), w.to_string())),
                )
                .collect(),
            agent_temp_dirs: crate::holders::scratch_dirs(),
            model_idle_days: 30,
            keep: vec![],
            local_files: vec![],
            roots: vec![],
            skipped: vec![],
            skip_kinds: vec![],
            rules: vec![],
            settings_error: None,
            only_looks: crate::platform::can_change().err(),
            only_kinds: crate::platform::ONLY_KINDS.iter().map(|k| k.to_string()).collect(),
            live: true,
        };
        crate::settings::apply(&mut cfg, &home);
        cfg
    }

    /// Nothing from the machine: state in `state_dir`, no host data, no agent dirs.
    pub fn isolated(state_dir: PathBuf) -> Self {
        Self {
            state_dir,
            claude_desktop_dir: None,
            claude_sessions_dir: None,
            chat_dirs: vec![],
            agent_dirs: vec![],
            recent_days: 0,
            device_days: 0,
            tool_days: 0,
            measure_size: true,
            max_scan_age_secs: 24 * 3600,
            check_processes: true,
            devices: false,
            simctl: None,
            android_sdk: None,
            avd_home: None,
            vm_dirs: vec![],
            trash_dir: None,
            own_trash_dir: None,
            hold_days: 30,
            dialog_on_x11: true,
            save_limit_bytes: 100 * 1024 * 1024,
            caches: false,
            xcode_dir: None,
            build_roots: vec![],
            build_stale_days: 30,
            worktree_build_days: 7,
            min_build_bytes: 20 * 1024 * 1024,
            cache_dirs: vec![],
            playwright_dir: None,
            rustup_home: None,
            gradle_dists: None,
            node_dirs: vec![],
            claude_versions: None,
            claude_bin: None,
            pyenv_versions: None,
            ios_backups: None,
            rustup: None,
            processes: false,
            min_process_hours: 24,
            session_quiet_hours: 24,
            ai: false,
            model_dirs: vec![],
            ai_data: vec![],
            agent_temp_dirs: vec![],
            model_idle_days: 0,
            keep: vec![],
            local_files: vec![],
            roots: vec![],
            skipped: vec![],
            skip_kinds: vec![],
            rules: vec![],
            settings_error: None,
            only_looks: None,
            only_kinds: vec![],
            live: false,
        }
    }

    /// More caution for one scan: everything used in the last `d` days stays. Never less than
    /// the settings ask for.
    pub fn at_least_days(&mut self, d: u32) {
        for days in [&mut self.recent_days, &mut self.device_days, &mut self.tool_days] {
            *days = d.max(*days);
        }
    }

    /// This configuration with the settings as they are on disk now. The app and the MCP
    /// server run for days; a rule the user changed must count from the next scan.
    pub fn current(&self) -> Self {
        if self.live { Self::from_env() } else { self.clone() }
    }

    /// Roots scanned when the user names none: the common code folders that exist.
    pub fn default_roots() -> Vec<PathBuf> {
        Self::from_env().scan_roots()
    }

    /// Whether the user turned `kind` off: still found and checked, never listed, offered or
    /// acted on.
    pub fn off(&self, kind: &str) -> bool {
        self.skip_kinds.iter().any(|k| k == kind)
    }

    /// Whether things of `kind` only show on this system: removing or stopping them wasn't
    /// tried here yet.
    pub fn closed(&self, kind: &str) -> bool {
        !self.only_kinds.is_empty() && !self.only_kinds.iter().any(|k| k == kind)
    }

    /// The same, holding what goes in `dir`: for a test whose resources go to the Trash on a
    /// made-up machine that has none.
    #[cfg(test)]
    pub(crate) fn holding_in(mut self, dir: &str) -> Self {
        self.own_trash_dir = Some(dir.into());
        self
    }

    /// Whether a resource of `kind` can go by `m` here: the system's gates (`can_change`,
    /// `ONLY_KINDS`), what the system carries out (`platform::can`), and for the Trash,
    /// whether there is one or a folder of sparekit's own to hold it.
    pub fn can(&self, kind: &str, m: crate::model::Method) -> crate::platform::Can {
        use crate::platform::Can;
        if m == crate::model::Method::None {
            return Can::Yes;
        }
        if self.only_looks.is_some() || self.closed(kind) {
            return Can::No("not_here");
        }
        if let Can::No(why) = crate::platform::can(m) {
            return Can::No(why);
        }
        if m == crate::model::Method::Trash && crate::own_trash::bin(self).is_none() {
            return Can::No("no_trash");
        }
        Can::Yes
    }

    /// Whether what `m` did to a resource of `kind` can be brought back here: the same
    /// gates, and what the system brings back (`platform::can_back`).
    pub fn can_back(&self, kind: &str, m: crate::model::Method) -> crate::platform::Can {
        use crate::platform::Can;
        if self.only_looks.is_some() || self.closed(kind) {
            return Can::No("not_here");
        }
        crate::platform::can_back(m)
    }

    /// The kinds this machine has no source for: no Xcode, no iPhone backups, no `simctl`.
    /// None of them is found, and the page doesn't name them.
    pub fn no_source(&self) -> Vec<&'static str> {
        let mut out = vec![];
        if self.xcode_dir.is_none() {
            out.extend(["xcode-derived", "xcode-device-support", "xcode-archive"]);
        }
        if self.ios_backups.is_none() {
            out.push("ios-backup");
        }
        if self.simctl.is_none() {
            out.extend(["sim-device", "sim-runtime", "proc-simulator"]);
        }
        out
    }

    /// Err on a machine where sparekit only looks.
    pub fn can_change(&self) -> Result<(), String> {
        self.only_looks.clone().map_or(Ok(()), Err)
    }

    pub fn scan_roots(&self) -> Vec<PathBuf> {
        if !self.roots.is_empty() {
            return self.roots.clone();
        }
        let home = home();
        crate::platform::places(&home)
            .work_folders
            .iter()
            .map(|d| home.join(d))
            .filter(|p| p.is_dir())
            .collect()
    }
}

/// A folder named by an environment variable, when it's an absolute path.
fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

