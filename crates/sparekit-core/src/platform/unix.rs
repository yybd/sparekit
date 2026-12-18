//! What macOS and Linux answer the same way: a file's numbers, links, who may read a file,
//! and whether a process is there.

use std::fs::{self, Metadata, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// A query's rows. Opened read-only, and if that fails (the folder can't take a lock file)
/// as the file stands, without its write-ahead log: only when that log holds nothing. What
/// is in it and not yet in the file may be the one open conversation, so a file read without
/// it is not a list that was read.
pub fn sqlite_rows(db: &Path, sql: &str) -> Option<Vec<serde_json::Value>> {
    let run = |uri: String| -> Option<Vec<serde_json::Value>> {
        let out = Command::new("sqlite3").args(["-readonly", "-json", &uri, sql]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        if text.trim().is_empty() {
            return Some(vec![]);
        }
        serde_json::from_str(&text).ok()
    };
    let p = db.to_string_lossy();
    run(format!("file:{p}?mode=ro")).or_else(|| {
        let waiting = match std::fs::metadata(format!("{p}-wal")) {
            Ok(m) => m.len() > 0,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if waiting { None } else { run(format!("file:{p}?immutable=1")) }
    })
}
