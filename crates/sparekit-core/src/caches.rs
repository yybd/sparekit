//! Build output and caches — Xcode's DerivedData and device support files, the build
//! folders of repos nobody has touched for a while, and package caches. Package caches are
//! shown with the command their own tool offers, and never removed by sparekit.
//!
//! Source: the git repos under the scan's roots, for build folders; each tool's own folder,
//!   from its environment variable or its default place, for caches and versions (rustup,
//!   pyenv, nvm, fnm, the Gradle wrapper, the Android SDK, Playwright, Claude Code); on
//!   macOS, ~/Library/Developer/Xcode and the iPhone backups folder. The running processes
//!   and the open files, for what is in use now.
//! Source absent: nothing found there; the scan names each missing folder as not on this
//!   machine. Where the system has no Xcode and no iPhone backups (Linux), those kinds have
//!   no source, and the scan doesn't name them.
//! Source unreadable: a folder that can't be read gives nothing, and the scan doesn't say so.
//!   When the processes can't be listed the scan says it couldn't run them, and every build
//!   folder is kept; open files that can't be read keep what they could be in, and a git
//!   command that fails keeps the build folder.
//! Doesn't see: build folders deeper than `BUILD_DEPTH` inside a repo, inside a hidden
//!   folder, across a nested repo or worktree, or in a repo outside the scan's roots; build
//!   folders and caches under `min_build_bytes` when sizes are measured. Caches of tools not
//!   on its list, Node versions of managers other than nvm and fnm, Python versions outside
//!   pyenv, Rust toolchains linked to a custom build, Claude Code versions that are links.
//! Tested by: tests/caches.rs build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back,
//!   derived_data_used_recently_is_kept_and_an_old_one_is_removable,
//!   package_caches_are_shown_with_their_command_and_never_removed, small_build_folders_are_not_listed,
//!   caches_off_finds_none, a_build_named_folder_that_git_tracks_is_kept
//!   tests/cases.rs a_kind_with_no_source_here_is_not_shown
//!   tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine, the_linux_layout_answers_the_same

use crate::config::Config;
use crate::discover::{walk, ROOT_DEPTH};
use crate::git;
use crate::hosts::CwdProc;
use crate::model::{Fact, Resource, Source};
use crate::util::tilde;
use crate::size::{is_build_dir, BUILD_DIRS};
use crate::util::each;
use crate::util::{canon, id_for, newest_mtime};
use std::fs;
use std::path::{Path, PathBuf};

/// How deep inside a repo build folders are looked for (monorepo packages).
pub(crate) const BUILD_DEPTH: u32 = 4;

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

pub(crate) fn item(kind: &str, path: &Path) -> Resource {
    Resource {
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

pub(crate) use crate::checks::recent;

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub now: u64,
    /// Processes and their working folders, for build folders.
    pub cwd: Result<Vec<CwdProc>, String>,
    /// Every open file, for anything that may be running or read right now.
    pub open: Result<Vec<CwdProc>, String>,
}

impl<'a> Ctx<'a> {
    pub fn new(cfg: &'a Config, now: u64) -> Self {
        let _look = crate::hosts::one_look();
        let (cwd, open) = if cfg.check_processes {
            (crate::hosts::cwd_processes(), crate::hosts::open_files())
        } else {
            (Ok(vec![]), Ok(vec![]))
        };
        Self { cfg, now, cwd, open }
    }

    /// What keeps `p` because something has a file in it open now.
    pub fn in_use(&self, p: &Path) -> Option<Fact> {
        match &self.open {
            Ok(list) => {
                let x = crate::hosts::using(list, p)?;
                Some(Fact::new("files_open", &[("command", x.command.clone()), ("pid", x.pid.to_string())]))
            }
            Err(_) => Some(f("open_unknown")),
        }
    }
}


/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[
    ("archive_hint", "to remove it yourself: Xcode → Window → Organizer"),
    ("archive_report_only", "sparekit doesn't remove archives: a shipped build's crash reports can't be read without its archive"),
    ("archive_symbols", "the built app and its debug symbols (dSYM)"),
    ("archive_uploaded", "it was uploaded to App Store Connect"),
    ("backup_data", "everything the device had when it was backed up"),
    ("backup_report_only", "sparekit doesn't remove backups: it may be the only copy of what was on the device"),
    ("build_repo", "in {repo}"),
    ("cache_cmd", "to clean it yourself: `{cmd}`"),
    ("cache_downloads", "downloads and build results, made again when needed"),
    ("cache_nocmd", "its tool has no safe clean command; it refills when deleted"),
    ("cb_cache", "the next install or build brings what it needs"),
    ("cb_claude", "`claude install {version}` (a download)"),
    ("cb_derived", "the next Xcode build (a full build and re-index)"),
    ("cb_device_support", "Xcode copies it again from the device when you connect it (a few minutes)"),
    ("cb_gradle_dist", "the Gradle wrapper of a project that asks for it (a download)"),
    ("cb_ndk", "Android Studio's SDK Manager, or `sdkmanager \"ndk;{version}\"` (a download)"),
    ("cb_node", "`{tool} install {version}` (a download)"),
    ("cb_playwright", "`npx playwright install` in the project that needs it (a download)"),
    ("cb_rust", "`rustup toolchain install {name}` (a download)"),
    ("cb_sdk_part", "the next Android build that needs it, or `sdkmanager \"{part}\"` (a download)"),
    ("held_note", "sparekit holds it for {days} days and then deletes it: the space comes back then"),
    ("derived_data", "Xcode's build products, logs and index for this project"),
    ("derived_orphan", "for {path}, which is no longer there"),
    ("derived_shared", "shared by every project"),
    ("derived_workspace", "for {path}"),
    ("python_report_only", "sparekit doesn't remove Python versions: virtual environments anywhere on the disk may be built on one"),
    ("trash_note", "goes to the Trash: the space comes back when you empty it"),
];

/// Build folders, Xcode's own, tools' caches, and the versions of tools no project needs.
use crate::provider::{Action, Kind};

pub const PROVIDER: crate::provider::Provider = crate::provider::Provider {
    id: "caches",
    kinds: &[
        // Found from: the git repos under the scan's roots, each walked a few levels down for folders
        //   with a build name (node_modules, target, .build, dist…); one under min_build_bytes isn't listed.
        // The owner's word: a root-owned policy may remove it on a machine no one sits at (2026-12-18).
        // Tested by: tests/caches.rs build_folder_of_an_old_repo_goes_to_the_trash_and_comes_back,
        //   build_folder_of_a_repo_worked_on_recently_is_kept, a_build_named_folder_that_git_tracks_is_kept,
        //   a_repos_build_folder_with_a_file_in_use_is_kept, small_build_folders_are_not_listed
        Kind { id: "build-dir", name: "build folder", action: Action::Trash, checks: &["proc_inside", "recent", "work"], loses: &["build_output"], comes_back: &["cb_build"], gone: &["gone_nothing"] },
        // Found from: on macOS, ~/Library/Developer/Xcode/DerivedData, one folder per project; its
        //   info.plist names the project's workspace.
        // The owner's word: a root-owned policy may remove it on a machine no one sits at (2026-12-18).
        // Tested by: tests/caches.rs derived_data_used_recently_is_kept_and_an_old_one_is_removable
        Kind { id: "xcode-derived", name: "Xcode DerivedData", action: Action::Trash, checks: &["proc_inside", "recent"], loses: &["derived_data"], comes_back: &["cb_derived"], gone: &["gone_logs"] },
        // Found from: on macOS, the Xcode folder's iOS, watchOS, tvOS and visionOS DeviceSupport
        //   folders, one folder per device system; the one copied last is kept for the device.
        // The owner's word: none.
        // Tested by: tests/caches.rs the_newest_device_support_is_kept
        Kind { id: "xcode-device-support", name: "Xcode device support", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_device_support"], gone: &["gone_nothing"] },
        // Found from: a fixed list of tools' cache folders (Homebrew, npm, pip, the Cargo registry…),
        //   and each system's own (on macOS CocoaPods, SwiftPM, Xcode's Previews and test simulators).
        // The owner's word: on the list a policy may name (2026-12-18); it only shows, so none removes it.
        // Tested by: tests/caches.rs package_caches_are_shown_with_their_command_and_never_removed
        Kind { id: "cache", name: "tool's cache", action: Action::Show, checks: &[], loses: &["cache_downloads"], comes_back: &["cb_cache"], gone: &["gone_nothing"] },
        // Found from: the Android SDK's ndk folder, one folder per version; the Gradle files of the
        //   repos under the scan's roots say which versions a project asks for.
        // The owner's word: none.
        // Tested by: tests/tools.rs an_ndk_goes_only_when_no_project_may_need_it
        //   src/tools.rs versions_in_gradle_text
        Kind { id: "android-ndk", name: "Android NDK", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_ndk"], gone: &["gone_nothing"] },
        // Found from: Playwright's browsers folder, one folder per browser build; its .links name
        //   the installs that use it, and each install's browsers.json the builds it needs.
        // The owner's word: none.
        // Tested by: tests/tools.rs a_browser_no_playwright_install_asks_for_goes
        //   src/tools.rs playwright_folder_names
        Kind { id: "playwright-browser", name: "Playwright browser", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_playwright"], gone: &["gone_nothing"] },
        // Found from: rustup's toolchains folder; rustup's settings.toml gives the default and the
        //   folder overrides, and rust-toolchain files in the repos the channels they ask for.
        // The owner's word: none.
        // Tested by: tests/tools.rs rust_toolchains_go_through_rustup
        //   src/tools.rs toolchain_names
        Kind { id: "rust-toolchain", name: "Rust toolchain", action: Action::Vendor, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_rust"], gone: &["gone_nothing"] },
        // Found from: on macOS, the Xcode folder's Archives, a folder per day of .xcarchive bundles;
        //   each one's Info.plist gives the app's name and version, and whether it was uploaded.
        // The owner's word: none.
        // Tested by: tests/tools.rs archives_are_only_shown
        Kind { id: "xcode-archive", name: "Xcode archive", action: Action::Show, checks: &[], loses: &["archive_symbols"], comes_back: &["cb_none"], gone: &["gone_archive"] },
        // Found from: the Gradle wrapper's dists folder, one gradle-* folder per distribution; each
        //   repo's gradle-wrapper.properties names the one it uses.
        // The owner's word: none.
        // Tested by: tests/tools.rs old_gradles_and_sdk_parts_go_when_no_project_names_them
        //   src/versions.rs what_projects_write
        Kind { id: "gradle-dist", name: "Gradle distribution", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_gradle_dist"], gone: &["gone_nothing"] },
        // Found from: the Android SDK's platforms and build-tools folders, one folder per API level
        //   or version; the repos' Gradle files name the levels and build tools they compile with.
        // The owner's word: none.
        // Tested by: tests/tools.rs old_gradles_and_sdk_parts_go_when_no_project_names_them
        //   src/versions.rs what_projects_write
        Kind { id: "android-sdk-part", name: "part of the Android SDK", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_sdk_part"], gone: &["gone_nothing"] },
        // Found from: the versions folders of nvm and fnm, one folder per version; the manager's
        //   default, and the repos' .nvmrc, .node-version, .tool-versions, mise.toml and package.json,
        //   say which are asked for.
        // The owner's word: none.
        // Tested by: tests/tools.rs node_versions_stay_when_anything_may_use_them
        //   src/versions.rs what_projects_write
        Kind { id: "node-version", name: "Node version", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_node"], gone: &["gone_nothing"] },
        // Found from: pyenv's versions folder, one folder per version.
        // The owner's word: none.
        // Tested by: tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine,
        //   the_fixture_answers_what_it_answered
        Kind { id: "python-version", name: "Python version", action: Action::Show, checks: &[], loses: &["downloaded_only"], comes_back: &["cb_none"], gone: &["gone_nothing"] },
        // Found from: ~/.local/share/claude/versions, one program file per version; the link
        //   ~/.local/bin/claude names the one in use.
        // The owner's word: none.
        // Tested by: tests/tools.rs old_claude_code_versions_go_and_the_one_in_use_stays
        Kind { id: "claude-version", name: "Claude Code version", action: Action::Trash, checks: &["proc_inside", "recent", "needed"], loses: &["downloaded_only"], comes_back: &["cb_claude"], gone: &["gone_nothing"] },
        // Found from: on macOS, ~/Library/Application Support/MobileSync/Backup, one folder per
        //   backup; its Info.plist gives the device's name.
        // The owner's word: none.
        // Tested by: tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine,
        //   the_fixture_answers_what_it_answered tests/cases.rs a_kind_with_no_source_here_is_not_shown
        Kind { id: "ios-backup", name: "iPhone or iPad backup", action: Action::Show, checks: &[], loses: &["backup_data"], comes_back: &["cb_none"], gone: &["gone_backup"] },
    ],
    words: WORDS,
    needs: &[],
    on: |cfg| cfg.caches,
    discover: |look| {
        let ctx = Ctx::new(look.cfg, look.now);
        match &ctx.cwd {
            Ok(p) => look.sources.push(Source::new("caches", "build-dir", "s_lsofBuild", &[("n", p.len().to_string())], format!("Processes working in a repo ({}): {} checked", crate::platform::LISTS_OPEN, p.len()))),
            Err(e) => {
                look.sources.push(Source::new("caches", "build-dir", "s_psFail", &[], format!("Processes working in a repo ({}): couldn't run", crate::platform::LISTS_OPEN)));
                look.notes.push(format!("Couldn't list running processes ({e}), so no build folder is marked removable."));
            }
        }
        discover(&ctx, &mut look.sources)
    },
    find: |cfg, old| find(&Ctx::new(cfg, crate::util::now_secs()), old),
};

/// Everything this module finds: (item, folder to measure).
pub fn discover(ctx: &Ctx, sources: &mut Vec<Source>) -> Vec<(Resource, Option<PathBuf>)> {
    let cfg = ctx.cfg;
    let mut out = Vec::new();
    let say = |sources: &mut Vec<Source>, kind: &str, code: &str, args: &[(&str, String)], en: String| sources.push(Source::new("caches", kind, code, args, en));
    match &cfg.xcode_dir {
        Some(x) if x.is_dir() => say(sources, "xcode-derived", "s_xcode", &[("path", tilde(x))], format!("Xcode's DerivedData and device support files ({})", tilde(x))),
        Some(x) => say(sources, "xcode-derived", "s_xcodeMissing", &[("path", tilde(x))], format!("Xcode's DerivedData ({}): not on this machine", tilde(x))),
        None => {}
    }
    if let Some(x) = cfg.xcode_dir.as_ref().filter(|d| d.is_dir()) {
        out.extend(derived_data(ctx, &x.join("DerivedData")));
        out.extend(device_support(ctx, x));
    }
    let repos = repos(cfg);
    // A repo worked on recently keeps its build folders (`build_item` says so), but they
    // are listed with their size: they are often the largest thing on the disk.
    let recent_repos = repos.iter().filter(|r| recent(ctx.now, repo_touched(r), cfg.build_stale_days, "repo_recent").is_some()).count();
    let (mb, d) = (cfg.min_build_bytes / (1024 * 1024), cfg.build_stale_days);
    say(
        sources,
        "build-dir",
        "s_build",
        &[("n", repos.len().to_string()), ("r", recent_repos.to_string()), ("mb", mb.to_string()), ("d", d.to_string())],
        format!(
            "Build folders (node_modules, target, .build…) of {mb} MB or more in {} repo(s) under the folders above; the {recent_repos} worked on in the last {d} days keep theirs; kept too if a process works in the repo or git tracks anything in them",
            repos.len()
        ),
    );
    let dirs = each(&repos, |repo| {
        let mut dirs = Vec::new();
        build_dirs(repo, BUILD_DEPTH, &mut dirs);
        dirs
    });
    let dirs: Vec<(&PathBuf, PathBuf)> = repos.iter().zip(dirs).flat_map(|(r, d)| d.into_iter().map(move |d| (r, d))).collect();
    out.extend(each(&dirs, |(repo, d)| (build_item(ctx, repo, d), Some(d.clone()))));
    out.extend(crate::tools::discover(ctx, &repos, sources));
    for (tool, dir, cmd) in &cfg.cache_dirs {
        let (code, state) = if dir.is_dir() { ("s_cache", "measured, never removed") } else { ("s_cacheMissing", "not on this machine") };
        say(sources, "cache", code, &[("name", tool.clone()), ("path", tilde(dir))], format!("{tool} cache ({}): {state}", tilde(dir)));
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
pub fn find(ctx: &Ctx, old: &Resource) -> Option<Resource> {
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
        "android-ndk" | "playwright-browser" | "rust-toolchain" | "gradle-dist" | "android-sdk-part" | "node-version" | "claude-version" => {
            crate::tools::discover(ctx, &repos(ctx.cfg), &mut vec![]).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
        }
        _ => None,
    }
}

// ---------- Xcode ----------

fn derived_data(ctx: &Ctx, dir: &Path) -> Vec<(Resource, Option<PathBuf>)> {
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
        it.holdings.extend(ctx.in_use(&p));
        if let Some(b) = recent(ctx.now, last, ctx.cfg.tool_days, "recent") {
            it.holdings.push(b);
        }
        it.looked_at(&["proc_inside", "recent"]);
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
    crate::platform::plist(plist, "WorkspacePath", "raw").map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn device_support(ctx: &Ctx, xcode: &Path) -> Vec<(Resource, Option<PathBuf>)> {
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
                it.holdings.push(Fact::new("newest_support", &[("platform", platform.to_string())]));
            }
            it.holdings.extend(ctx.in_use(&p));
            if let Some(b) = recent(ctx.now, last, ctx.cfg.tool_days, "recent") {
                it.holdings.push(b);
            }
            it.looked_at(&["proc_inside", "recent", "needed"]);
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

pub fn build_item(ctx: &Ctx, repo: &Path, dir: &Path) -> Resource {
    let mut it = item("build-dir", dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rel = dir.strip_prefix(repo).map(|r| r.to_string_lossy().into_owned()).unwrap_or(name.clone());
    let repo_name = repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    it.name = format!("{repo_name}/{rel}");
    let touched = repo_touched(repo);
    // A build, or an install, changes the folder's upper levels without touching git.
    let own = crate::worktree_builds::last_used(dir, crate::worktree_builds::USED_DEPTH);
    let last = touched.max(own);
    it.last_used = last;
    it.fingerprint = format!("{:?}", last);

    if let Some(b) = recent(ctx.now, last, ctx.cfg.build_stale_days, "repo_recent") {
        it.holdings.push(b);
    }
    it.looked_at(&["recent"]);
    match &ctx.cwd {
        Ok(procs) => {
            // sparekit's own MCP server stands in the repo of the agent that started it. The
            // agent does too, and counts by itself.
            if let Some(p) = crate::hosts::using(procs, repo) {
                it.holdings.push(Fact::new("procs_in_repo", &[("pid", p.pid.to_string()), ("command", p.command.clone())]));
            }
        }
        Err(_) => it.holdings.push(f("procs_unknown_repo")),
    }
    if it.holdings.is_empty() {
        it.holdings.extend(ctx.in_use(dir));
    }
    it.looked_at(&["proc_inside"]);
    build_output_checks(repo, &rel, &mut it);
    // It reads the whole folder: last, and only when it could change the answer.
    if it.holdings.is_empty() {
        crate::worktree_builds::contents(ctx.cfg, repo, &rel, &mut it);
        it.looked_at(&["work"]);
    }
    it.facts.push(Fact::new("build_repo", &[("repo", crate::util::tilde(repo))]));
    it.loses.push(Fact::new("build_output", &[("name", name.clone())]));
    let how = BUILD_DIRS.iter().find(|(n, _)| *n == name).map(|(_, h)| h.to_string()).unwrap_or_default();
    it.comes_back = Fact::new("cb_build", &[("name", name), ("how", how)]);
    trash(ctx.cfg, &mut it);
    it
}

/// Only what git ignores and doesn't track is build output.
pub(crate) fn build_output_checks(repo: &Path, rel: &str, it: &mut Resource) {
    if !git::ok(repo, &["check-ignore", "-q", &format!("{rel}/")]) {
        it.holdings.push(f("not_ignored"));
    }
    match git::run(repo, &["ls-files", "--", rel]) {
        Ok(s) if s.trim().is_empty() => {}
        Ok(_) => it.holdings.push(f("tracked_files")),
        Err(_) => it.holdings.push(f("not_ignored")),
    }
}

// ---------- Package caches ----------

fn cache_item(tool: &str, dir: &Path, cmd: &str) -> Resource {
    let mut it = item("cache", dir);
    it.name = tool.to_string();
    it.method = crate::model::Method::None;
    it.holdings.push(Fact::new("cache_report_only", &[("tool", tool.to_string())]));
    it.loses.push(f("cache_downloads"));
    it.comes_back = f("cb_cache");
    it.facts.push(if cmd.is_empty() {
        f("cache_nocmd")
    } else {
        Fact::new("cache_cmd", &[("cmd", cmd.to_string())])
    });
    it
}

/// It goes to the Trash: possible only when there is one, on the same disk.
pub(crate) fn trash(cfg: &Config, it: &mut Resource) {
    it.method = crate::model::Method::Trash;
    let dir = match crate::own_trash::bin(cfg) {
        Some((dir, false)) => {
            it.facts.push(f("trash_note"));
            dir
        }
        // The holding folder is made at the first removal: its disk is that of the
        // nearest folder above it that exists.
        Some((dir, true)) => {
            it.facts.push(Fact::new("held_note", &[("days", cfg.hold_days.to_string())]));
            dir.ancestors().find(|d| d.is_dir()).unwrap_or(dir)
        }
        // There is none: the check of what can be done here says so (`Config::can`).
        None => {
            it.facts.push(f("trash_note"));
            return;
        }
    };
    let disk = |p: &Path| fs::metadata(p).ok().map(|m| crate::platform::meta(&m).dev);
    if it.path.iter().chain(&it.extra_paths).any(|p| disk(p).is_some_and(|d| Some(d) != disk(dir))) {
        it.holdings.push(f("other_disk"));
    }
}
