//! Linux. What is a file under `/proc` or `/etc` is read in `procfs`, which has the tests;
//! this file says where those are, and answers the rest. A scan was compared with the
//! system's own tools on a real machine (docs/linux.md), and every kind is removed here.
//!
//! System: Linux. Every step of the order in docs/systems.md is open (6, stopping processes,
//!   as far as it can): `ONLY_KINDS` is empty, by the owner's word of 2026-12-19.
//! Facts it gives: processes, open files, sockets, services (systemd) and memory from
//!   `/proc`; this computer from `/etc/machine-id`; the disk. Unknown: the bytes a file
//!   shares on btrfs, XFS, ZFS or bcachefs, so what a removal frees there. Not there:
//!   property lists, local snapshots (counted as none), reading a folder in one call.
//!   Programs keep their records where XDG says, `{app}` `XDG_CONFIG_HOME` (`.config`),
//!   `{caches}` `XDG_CACHE_HOME` (`.cache`), `{data}` `XDG_DATA_HOME` (`.local/share`);
//!   the temp folder is `/tmp`, sparekit's own files under `XDG_STATE_HOME`; the trash is
//!   the desktop's, in `{data}/Trash`.
//! Methods it carries out: all but `simctl`'s, which are review (no simulators here). It
//!   brings back what went to the trash and a worktree; what `rustup` deleted and a stopped
//!   process don't come back.
//! Tested by: src/platform/linux.rs only_the_button_that_does_it_is_a_yes,
//!   a_place_is_where_the_user_set_it_or_the_usual_one,
//!   a_thing_in_the_desktops_trash_has_its_note_and_loses_it_when_it_comes_back;
//!   src/platform/procfs.rs processes_are_read_whole_whatever_they_call_themselves,
//!   open_files_name_the_folder_a_process_works_in, sockets_services_and_memory,
//!   the_systems_own_programs_read_in_part_leave_the_folders_alone,
//!   a_process_that_ends_right_after_a_failed_read_holds_nothing;
//!   src/platform/mod.rs every_method_has_an_answer_on_every_system;
//!   tests/cases.rs a_kind_with_no_source_here_is_not_shown,
//!   a_method_the_system_cant_carry_out_is_review_and_shown, restore_refuses_where_the_system_cant_bring_back;
//!   tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine

use super::{procfs, Mem, Open, Places, Process, Socket};
use crate::memory::Memory;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const PROC: &str = "/proc";

pub fn can_change() -> Result<(), String> {
    Ok(())
}

/// Every method but `simctl`'s: there are no simulators here.
pub fn can(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash | RustupUninstall | Terminate | Worktree => super::Can::Yes,
        SimctlDelete | SimctlRuntimeDelete | SimctlShutdown => super::Can::No("not_here"),
    }
}

/// What a method did that this system brings back: what went to the trash, and a worktree.
/// What a tool deleted, and a process that ended, don't come back by sparekit.
pub fn can_back(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash | Worktree => super::Can::Yes,
        SimctlDelete | SimctlRuntimeDelete | RustupUninstall | Terminate | SimctlShutdown => super::Can::No("not_back"),
    }
}

/// What lists the files and folders processes have open: named where a scan says what it read.
pub const LISTS_OPEN: &str = "/proc";
/// This system's name, and what says which programs it keeps running.
pub const OS: &str = "Linux";
pub const LISTS_SERVICES: &str = "systemd";

/// Empty: every kind is removed here, as on macOS (the owner's word, 2026-12-19).
pub const ONLY_KINDS: &[&str] = &[];

/// Where the system's own programs are, and those of installed apps: a process of one,
/// left with no parent, isn't something a developer forgot. `/usr/bin` and `/usr/local`
/// and `/opt` are not here: `node` and `python` live there.
pub const SYSTEM_PROGRAMS: &[&str] = &["/usr/lib/", "/usr/lib64/", "/usr/libexec/", "/usr/sbin/", "/sbin/", "/lib/", "/lib64/", "/usr/share/", "/snap/", "/var/lib/"];

/// Where apps are installed: an app standing in its own folder isn't working on a project.
pub const APP_FOLDERS: &[&str] = &["/opt", "/snap", "/usr/share", "/usr/lib"];

/// The name a thing takes in the trash: its own, and a number after it when that is taken.
pub fn in_trash(_dir: &Path, name: &str, n: u32) -> String {
    if n <= 1 {
        name.to_string()
    } else {
        format!("{name} {n}")
    }
}

/// A file the system keeps among the things in the trash, not a thing put there.
pub fn trash_note(name: &str) -> bool {
    name == ".DS_Store"
}

/// The desktop's trash keeps a note beside each thing in it, saying where it was and
/// when: without it the file manager shows the thing with no way back. Written only
/// for a move into a trash's `files` folder; sparekit's own holding folder has none.
pub fn trashed(from: &Path, to: &Path) {
    let Some(info) = info_of(to) else { return };
    let _ = std::fs::create_dir_all(info.parent().unwrap_or(Path::new("/")));
    // Every byte but letters, digits and `/-_.~` is written as %XX.
    let path: String = from.to_string_lossy().bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let at = crate::util::iso(crate::util::now_secs());
    let _ = std::fs::write(info, format!("[Trash Info]\nPath={path}\nDeletionDate={}\n", at.trim_end_matches('Z')));
}

/// The note goes when the thing is moved back.
pub fn untrashed(to: &Path) {
    if let Some(info) = info_of(to) {
        let _ = std::fs::remove_file(info);
    }
}

/// `Trash/info/<name>.trashinfo` for `Trash/files/<name>`.
fn info_of(to: &Path) -> Option<PathBuf> {
    let files = to.parent().filter(|p| p.file_name().is_some_and(|n| n == "files"))?;
    let mut name = to.file_name()?.to_os_string();
    name.push(".trashinfo");
    Some(files.parent()?.join("info").join(name))
}

/// The last reading of every process's processor time, and when it was made.
static EARLIER: std::sync::Mutex<Option<(std::collections::HashMap<i32, (u64, u64)>, std::time::Instant)>> = std::sync::Mutex::new(None);

/// How far apart two readings must be to say how busy a process is: at 100 ticks a second,
/// a process using 2% of a processor shows in half a second.
const APART: std::time::Duration = std::time::Duration::from_millis(500);

/// Every process, with how busy it is now: its processor time is read twice, `APART` or
/// more from each other. A process that idled for days and began working a minute ago is
/// busy, which its average over its whole life would hide.
pub fn processes() -> Result<Vec<Process>, String> {
    // SAFETY: sysconf only reads a setting.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let hz = u64::try_from(hz).ok().filter(|n| *n > 0).unwrap_or(100);
    let mut earlier = EARLIER.lock().unwrap_or_else(|e| e.into_inner());
    let (was, at) = match earlier.take().filter(|(_, at)| at.elapsed() >= APART) {
        Some(r) => r,
        None => {
            let r = (procfs::ticks(Path::new(PROC)), std::time::Instant::now());
            std::thread::sleep(APART);
            r
        }
    };
    let out = procfs::processes(Path::new(PROC), hz, Some((&was, at.elapsed().as_secs_f64())));
    // Kept for the next reading of this run; an old one would say what it did, not what it does.
    *earlier = (at.elapsed() < std::time::Duration::from_secs(60)).then_some((was, at));
    out
}

pub fn open_files(only_cwd: bool) -> Result<Vec<Open>, String> {
    procfs::open_files(Path::new(PROC), only_cwd, super::unix::uid())
}

pub fn sockets() -> Result<Vec<Socket>, String> {
    procfs::sockets(Path::new(PROC))
}

pub fn services() -> Result<HashSet<i32>, String> {
    procfs::services(Path::new(PROC))
}

pub fn memory(pid: i32) -> Mem {
    procfs::memory(Path::new(PROC), pid)
}

pub fn memory_of_all() -> Option<Vec<super::Share>> {
    procfs::memory_of_all(Path::new(PROC))
}

pub fn memory_now() -> Option<Memory> {
    let mut m = procfs::memory_now(Path::new(PROC))?;
    let names: Vec<String> = processes().unwrap_or_default().into_iter().map(|p| p.name).collect();
    m.vms = crate::memory::vms(&names.join("\n"));
    Some(m)
}

pub fn computer() -> Option<[u8; 16]> {
    procfs::computer(Path::new("/etc/machine-id"))
}

pub fn os_version() -> Option<String> {
    procfs::os_version(Path::new("/etc/os-release"))
}

/// (free, full size) of the volume `path` is on.
pub fn disk_bytes(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the struct is plain numbers, and the call fills it or fails.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)]
    Some((s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
}

/// Linux has no one call that answers for a whole folder: it is read one file at a time.
pub fn list_in_full(_: &Path, _: bool) -> Option<Vec<crate::list::Entry>> {
    None
}

/// File systems where two files can share blocks: deleting one of them may free nothing.
const SHARES_BLOCKS: &[i64] = &[
    0x9123_683E, // btrfs
    0x5846_5342, // XFS, when made with reflinks
    0x2FC1_2FC1, // ZFS
    0xCA45_1A4E, // bcachefs
];

/// The bytes of one file that no other file shares. Where files never share blocks, that is
/// all it takes on disk; where they may, it isn't asked yet, and what a removal frees
/// stays unknown.
pub fn private_bytes(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).ok()?;
    let dir = if m.is_dir() { p } else { p.parent()? };
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: the struct is plain numbers, and the call fills it or fails.
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)]
    let kind = s.f_type as i64 & 0xFFFF_FFFF;
    (!SHARES_BLOCKS.contains(&kind)).then(|| m.blocks() * 512)
}

/// Property lists are Xcode's: there are none to read here.
pub fn plist(_: &Path, _: &str, _: &str) -> Option<String> {
    None
}

/// Snapshots that hold deleted files' space (btrfs, Timeshift) aren't counted yet.
pub fn local_snapshots() -> usize {
    0
}

/// The program that shows a dialog, where the system's packages put it. Never by name: a
/// program of that name earlier in `PATH` would answer for the person.
const DIALOG: &str = "/usr/bin/zenity";

/// The dialog program, when there is a screen to show it on and the program is the
/// system's own: a file of root's that nobody else can write.
///
/// `any_screen` off: only under Wayland, where no other program can press its button.
fn dialog(program: &Path, any_screen: bool) -> Option<&Path> {
    use std::os::unix::fs::MetadataExt;
    let set = |v: &str| std::env::var_os(v).is_some_and(|s| !s.is_empty());
    let screen = set("WAYLAND_DISPLAY") || (any_screen && set("DISPLAY"));
    let m = std::fs::metadata(program).ok()?;
    (screen && m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0).then_some(program)
}

/// `alert` can show something here: a desktop is running and has the dialog program.
pub fn has_alert(any_screen: bool) -> bool {
    dialog(Path::new(DIALOG), any_screen).is_some()
}

/// A dialog with two buttons; true only when the person pressed `yes`. Return and Escape
/// answer no, and so does a dialog nobody answered in ten minutes or that couldn't be shown.
pub fn alert(any_screen: bool, title: &str, text: &str, no: &str, yes: &str) -> bool {
    let Some(program) = dialog(Path::new(DIALOG), any_screen) else { return false };
    asked(program, any_screen, title, text, no, yes)
}

/// The words go in as one argument each, after their option's name, and are shown as they
/// are: no markup is read from them.
fn asked(program: &Path, any_screen: bool, title: &str, text: &str, no: &str, yes: &str) -> bool {
    let mut ask = std::process::Command::new(program);
    if !any_screen {
        // Whatever the environment says, not through X11.
        ask.env("GDK_BACKEND", "wayland");
    }
    // The words are UTF-8 whatever this process was started with: where the locale isn't,
    // the dialog refuses any word that isn't ASCII.
    let utf8 = ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).is_some_and(|l| {
        let l = l.to_lowercase();
        l.contains("utf-8") || l.contains("utf8")
    });
    if !utf8 {
        ask.env("LC_ALL", "C.UTF-8");
    }
    let out = ask
        // Only options every version has: one it doesn't know ends it, which is a no.
        .args(["--question", "--no-markup", "--default-cancel", "--width=560", "--timeout=600"])
        .args([format!("--title={title}"), format!("--text={text}"), format!("--ok-label={yes}"), format!("--cancel-label={no}")])
        .stdin(std::process::Stdio::null())
        .output();
    // 0 is the button that does it; 1 is the other one or Escape, 5 is nobody answering.
    matches!(out, Ok(o) if o.status.code() == Some(0))
}

/// Show a folder to the person, in the desktop's file manager, when there is one.
pub fn show(folder: &Path) {
    open(&folder.to_string_lossy());
}

/// Open a link or a folder in whatever the desktop uses for it.
pub fn open(what: &str) {
    let _ = std::process::Command::new("xdg-open").arg(what).stdin(std::process::Stdio::null()).spawn().and_then(|mut c| c.wait());
}

/// Put a text where the person can paste it from. False when the desktop has no way.
pub fn copy(text: &str) -> bool {
    use std::io::Write;
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty());
    let ways: &[&[&str]] = if wayland { &[&["wl-copy"], &["xclip", "-selection", "clipboard"]] } else { &[&["xclip", "-selection", "clipboard"], &["xsel", "--clipboard", "--input"]] };
    ways.iter().any(|w| {
        let child = std::process::Command::new(w[0]).args(&w[1..]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        child.is_ok_and(|mut c| {
            let wrote = c.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
            c.wait().is_ok_and(|s| s.success()) && wrote
        })
    })
}

pub fn state_dir(home: &Path) -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/state")).join("sparekit")
}

/// Where programs put what they need only while they run.
pub fn temp() -> PathBuf {
    PathBuf::from("/tmp")
}

/// A place under the home folder. `{app}` is where programs keep their data, `{caches}`
/// what they can make again, `{data}` what tools put beside those.
/// Each is where the user's `XDG_…_HOME` says, when that is a whole path.
pub fn place(home: &Path, p: &str) -> PathBuf {
    for (token, var, usual) in [("{app}", "XDG_CONFIG_HOME", ".config"), ("{caches}", "XDG_CACHE_HOME", ".cache"), ("{data}", "XDG_DATA_HOME", ".local/share")] {
        if let Some(rest) = p.strip_prefix(token) {
            return placed(home, std::env::var_os(var).map(PathBuf::from), usual, rest);
        }
    }
    home.join(p)
}

/// `rest` under the folder the user set, or under the usual one in the home folder.
fn placed(home: &Path, set: Option<PathBuf>, usual: &str, rest: &str) -> PathBuf {
    let base = set.filter(|d| d.is_absolute()).unwrap_or_else(|| home.join(usual));
    match rest.trim_start_matches('/') {
        "" => base,
        rest => base.join(rest),
    }
}

pub fn places(home: &Path) -> Places {
    Places {
        // The desktop's trash. A machine with no desktop has none, and what would go there stays.
        trash: Some(std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("Trash/files")),
        android_sdk: home.join("Android/Sdk"),
        xcode: None,
        ios_backups: None,
        simctl: None,
        vm_dirs: vec![("libvirt".into(), home.join(".local/share/libvirt/images"))],
        cache_dirs: vec![("Yarn", "{caches}/yarn", "yarn cache clean")],
        rustup: vec!["/usr/bin/rustup".into(), "/usr/local/bin/rustup".into()],
        work_folders: vec!["Developer", "Projects", "projects", "code", "src"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the button that does it is a yes: the other one, Escape, nobody answering and a
    /// program that didn't run are all a no. Each word reaches the program as its own
    /// argument, whatever is in it.
    #[test]
    fn only_the_button_that_does_it_is_a_yes() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let program = |code: &str| {
            let p = t.path().join(format!("says-{code}"));
            std::fs::write(&p, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\necho \"${{LC_ALL:-${{LC_CTYPE:-$LANG}}}}\" > \"$0.locale\"\nexit {code}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        assert!(asked(&program("0"), true, "Remove?", "a\n--ok-label=x; $(touch /nowhere)", "Keep", "Remove"));
        let args = std::fs::read_to_string(t.path().join("says-0.args")).unwrap();
        assert!(args.contains("--default-cancel") && args.contains("--no-markup") && args.contains("--text=a\n--ok-label=x; $(touch /nowhere)\n"), "{args}");
        // Whatever this process was started with, the dialog reads its words as UTF-8.
        let locale = std::fs::read_to_string(t.path().join("says-0.locale")).unwrap().to_lowercase();
        assert!(locale.contains("utf-8") || locale.contains("utf8"), "{locale}");
        for code in ["1", "5", "255"] {
            assert!(!asked(&program(code), true, "Remove?", "a", "Keep", "Remove"), "{code}");
        }
        assert!(!asked(&t.path().join("not-there"), true, "Remove?", "a", "Keep", "Remove"));
        // A program the user could have written isn't asked at all, screen or no screen.
        assert_eq!(dialog(&program("0"), true), None);
    }

    #[test]
    fn a_place_is_where_the_user_set_it_or_the_usual_one() {
        let home = Path::new("/home/me");
        assert_eq!(placed(home, None, ".cache", "/pip"), Path::new("/home/me/.cache/pip"));
        assert_eq!(placed(home, Some("/fast/cache".into()), ".cache", "/pip"), Path::new("/fast/cache/pip"));
        assert_eq!(placed(home, Some("relative".into()), ".cache", "/pip"), Path::new("/home/me/.cache/pip"), "the rule: only a whole path counts");
        assert_eq!(placed(home, None, ".config", ""), Path::new("/home/me/.config"));
        assert_eq!(place(home, ".npm/_cacache"), Path::new("/home/me/.npm/_cacache"));
    }

    #[test]
    fn a_thing_in_the_desktops_trash_has_its_note_and_loses_it_when_it_comes_back() {
        let t = tempfile::tempdir().unwrap();
        let files = t.path().join("Trash/files");
        std::fs::create_dir_all(&files).unwrap();
        let to = files.join("node_modules 2");
        trashed(Path::new("/home/me/my repo/node_modules"), &to);
        let info = t.path().join("Trash/info/node_modules 2.trashinfo");
        let text = std::fs::read_to_string(&info).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("[Trash Info]"));
        assert_eq!(lines.next(), Some("Path=/home/me/my%20repo/node_modules"));
        let date = lines.next().unwrap().strip_prefix("DeletionDate=").unwrap();
        assert!(date.len() == 19 && date.as_bytes()[10] == b'T', "{date}");
        untrashed(&to);
        assert!(!info.exists());
        // sparekit's own holding folder is no trash: nothing is written beside it.
        let held = t.path().join("held/1700000000-1/node_modules");
        trashed(Path::new("/home/me/repo/node_modules"), &held);
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }
}
