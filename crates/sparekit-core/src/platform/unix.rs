//! What macOS and Linux answer the same way: a file's numbers, links, who may read a file,
//! and whether a process is there.

use std::fs::{self, Metadata, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The administrator, whose file a policy has to be.
pub const ADMIN: u32 = 0;

pub fn meta(m: &Metadata) -> super::Meta {
    super::Meta {
        dev: m.dev(),
        ino: m.ino(),
        links: m.nlink(),
        bytes: m.blocks() * 512,
        modified: u64::try_from(m.mtime()).ok(),
        read: u64::try_from(m.atime()).ok(),
        changed: m.ctime(),
        owner: m.uid(),
        others_write: m.mode() & 0o022 != 0,
    }
}

pub use std::os::unix::fs::symlink;

/// A file opened with this is made readable by its owner only.
pub fn private(o: &mut OpenOptions) {
    o.mode(0o600);
}

/// Take away everyone else's access, and never add any. Links aren't followed.
pub fn only_mine(p: &Path, mode: u32) {
    let Ok(m) = fs::symlink_metadata(p) else { return };
    let now = m.permissions().mode() & 0o777;
    if !m.is_symlink() && now & !mode != 0 {
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(now & mode));
    }
}

/// The path these bytes spell: a path here is bytes, in no one encoding.
pub fn path_of(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

pub fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; it only asks whether the pid is there.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The user sparekit runs as.
pub fn uid() -> u32 {
    // SAFETY: getuid can't fail and touches no memory.
    unsafe { libc::getuid() }
}

/// Ask a process to end. It is asked, never killed: the caller has just seen that this pid,
/// above 1, is the user's own and is the process it means.
pub fn ask_to_end(pid: i32) {
    // SAFETY: sends a signal to a pid the caller checked.
    unsafe { libc::kill(pid, libc::SIGTERM) };
}

/// A resolved path is already in its one form here.
pub fn one_form(p: PathBuf) -> PathBuf {
    p
}

/// `p` is `dir` or inside it, folder by folder: spelling and case count.
pub fn inside(p: &Path, dir: &Path) -> bool {
    p.starts_with(dir)
}

/// Which file a path names now, apart from what it holds: its volume, its number there, and
/// when it was made (the last change to the file itself where the system keeps no such
/// date). A folder made again at the same path is another one, even when the system gives it
/// the old number. Empty when nothing is there. Links aren't followed.
pub fn identity(p: &std::path::Path) -> String {
    let Ok(m) = std::fs::symlink_metadata(p) else { return String::new() };
    let made = m
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| format!("b{}.{:09}", d.as_secs(), d.subsec_nanos()))
        .unwrap_or_else(|| format!("c{}.{:09}", m.ctime(), m.ctime_nsec()));
    format!("{}:{}:{made}", m.dev(), m.ino())
}
