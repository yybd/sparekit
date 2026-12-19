//! Linux: enough to scan, and no more. What is a file under `/proc` or `/etc` is read in
//! `procfs`, which has the tests; this file says where those are, and answers the rest.
//! A scan was compared with the system's own tools on a real machine (docs/linux.md), and
//! one kind is removed here so far: `ONLY_KINDS`.

use super::{procfs, Mem, Open, Places, Process, Socket};
use crate::memory::Memory;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const PROC: &str = "/proc";

pub fn can_change() -> Result<(), String> {
    Ok(())
}

/// The kinds sparekit removes here, and brings back: build folders of repos, which come
/// back by a build. Worktrees, processes, sessions and every other kind are shown and
/// stay, until each was tried on a real machine.
pub const ONLY_KINDS: &[&str] = &["build-dir"];

pub fn processes() -> Result<Vec<Process>, String> {
    // SAFETY: sysconf only reads a setting.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    procfs::processes(Path::new(PROC), u64::try_from(hz).ok().filter(|n| *n > 0).unwrap_or(100))
}

pub fn open_files(only_cwd: bool) -> Result<Vec<Open>, String> {
    procfs::open_files(Path::new(PROC), only_cwd)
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

/// No dialog is shown here yet: a person answers in the terminal.
pub const HAS_ALERT: bool = false;

pub fn alert(_: &str, _: &str, _: &str, _: &str) -> bool {
    false
}

/// Show a folder to the person, in the desktop's file manager, when there is one.
pub fn show(folder: &Path) {
    let _ = std::process::Command::new("xdg-open").arg(folder).status();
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
pub fn place(home: &Path, p: &str) -> PathBuf {
    home.join(p.replacen("{app}", ".config", 1).replacen("{caches}", ".cache", 1).replacen("{data}", ".local/share", 1))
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
        cache_dirs: vec![],
        rustup: vec!["/usr/bin/rustup".into(), "/usr/local/bin/rustup".into()],
        work_folders: vec!["Developer", "Projects", "projects", "code", "src"],
    }
}
