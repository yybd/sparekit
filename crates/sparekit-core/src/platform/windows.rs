//! Windows, through its own calls (`windows-sys`); a path's one form is worked in `winpath`,
//! who works in a folder in `winopen`, the Recycle Bin's names and notes in `winbin`, each
//! with its tests. docs/windows.md says how each answer was chosen.
//!
//! System: Windows. Steps 2 and 4 of the order in docs/systems.md: who works inside a folder
//!   is read, and the Recycle Bin is carried out; `can_change` closes the system, and only
//!   `scan` ships, until a scan has been checked by hand on a real machine against the
//!   system's own tools, and a build folder has gone to the bin and come back there.
//! Facts it gives: processes with their command lines, owners and processor time
//!   (`CreateToolhelp32Snapshot`, `NtQueryInformationProcess`), each process's user from
//!   its SID (`WTSEnumerateProcessesEx`, elevated ones included); who works inside a folder,
//!   read three ways, by the rules in `winopen`: a process's working folder from its own
//!   memory, the files its handles name (the system's list of handles), and its program and
//!   modules (a process Windows protects, read in part, leaves the folders alone: the owner's
//!   word, 21.12.2026); TCP sockets
//!   (`GetExtendedTcpTable`), the service manager's processes, each process's memory and
//!   the machine's, this computer (`MachineGuid`) and the system's version, the disk, a
//!   file's identity (volume serial and file index). Unknown: a file a process mapped and
//!   then closed (no handle, no module); a file's links, volume and number from its metadata alone (one link, volume 0); its
//!   allocated bytes there (its size, to whole 4 KB clusters); who owns a file, so no policy
//!   file is the administrators'; the bytes a file shares on ReFS. Not there: property
//!   lists, local snapshots (Volume Shadow Copies, counted as none), reading a folder in one
//!   call, a way to ask a process to end, a dialog
//!   (until the app's step). Programs keep their records in `{app}` `%APPDATA%`, what they
//!   can make again in `{caches}` and `{data}` `%LOCALAPPDATA%`; sparekit's own files in
//!   `%LOCALAPPDATA%\sparekit`; the temp folder is the user's. The trash is this user's
//!   Recycle Bin on the system's drive (`C:\$Recycle.Bin\<SID>`), once Windows has made it.
//! Methods it carries out: `none`, and `trash`: renamed into the Recycle Bin on the same
//!   drive under a name as Windows gives it, with the note Explorer reads beside it, and back
//!   by the same rename (a rename never deletes, whether the bin is full or off; a thing on
//!   another drive fails, and nothing moves). Every other is review (`not_here`), and nothing
//!   else it did comes back.
//! Tested by: src/platform/winpath.rs every_spelling_of_a_path_comes_to_one_form,
//!   inside_is_by_folder_whatever_the_case_and_spelling;
//!   src/platform/winbin.rs a_thing_in_the_bin_is_named_as_windows_names_it,
//!   the_note_says_where_a_thing_was_and_when_it_went;
//!   src/platform/windows.rs a_folder_goes_into_the_bin_with_its_note_and_comes_back;
//!   src/platform/winopen.rs each_way_of_reading_a_process_is_listed_in_one_form,
//!   each_way_failing_alone_is_couldnt_look, whose_a_process_is_and_one_that_ended,
//!   a_protected_process_read_in_part_leaves_the_folders_alone;
//!   src/platform/mod.rs every_method_has_an_answer_on_every_system,
//!   this_system_answers_every_fact

use super::{Mem, Meta, Open, Places, Process, Socket};
use crate::memory::Memory;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{Metadata, OpenOptions};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, FILETIME, HANDLE, INVALID_HANDLE_VALUE};

/// Only `scan` until who works inside a folder is read here (docs/systems.md, step 2).
pub fn can_change() -> Result<(), String> {
    Err("sparekit only looks on Windows for now: who works in a folder and the Recycle Bin haven't been checked by hand on a real machine yet".into())
}

/// Only `none` for now: the Recycle Bin, a worktree's removal and the tools' own ways each
/// open in their step of stage 9, and there is no way to ask a process to end.
pub fn can(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash => super::Can::Yes,
        RustupUninstall | Terminate | Worktree | SimctlDelete | SimctlRuntimeDelete | SimctlShutdown => super::Can::No("not_here"),
    }
}

pub fn can_back(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash => super::Can::Yes,
        Worktree | SimctlDelete | SimctlRuntimeDelete | RustupUninstall | Terminate | SimctlShutdown => super::Can::No("not_back"),
    }
}

/// What lists the files and folders processes have open: named where a scan says what it read.
pub const LISTS_OPEN: &str = "the processes' own memory and the system's list of handles";
pub const OS: &str = "Windows";
pub const LISTS_SERVICES: &str = "the service manager";

/// Empty, while `can_change` closes the whole system.
pub const ONLY_KINDS: &[&str] = &[];

/// The system's own programs. `Program Files` is not here: `node` and `python` live there.
pub const SYSTEM_PROGRAMS: &[&str] = &[r"C:\Windows\"];

/// Where apps are installed: an app standing in its own folder isn't working on a project.
pub const APP_FOLDERS: &[&str] = &[r"C:\Program Files", r"C:\Program Files (x86)", r"C:\Windows"];

const fn fnv(s: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    let mut i = 0;
    while i < s.len() {
        h ^= s[i] as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}

/// A user here is a SID, not a number: sparekit compares users by a number made from the
/// SID's text. `NOBODY` is a user that couldn't be read, never anyone's.
const NOBODY: u32 = u32::MAX;
/// The Administrators group.
pub const ADMIN: u32 = fnv(b"S-1-5-32-544");

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

/// Seconds since 1970 from a FILETIME (100 ns since 1601); None before 1970.
fn secs(ft: FILETIME) -> Option<u64> {
    let t = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    (t / 10_000_000).checked_sub(11_644_473_600)
}

fn ticks(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// A handle that is closed when it goes.
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this file and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: i32) -> Option<Owned> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: asks for a handle to read a process's details; null when it can't be had.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(Owned(h))
}

/// A file opened for its details only: links aren't followed, and anyone may go on using it.
fn open_file(p: &Path) -> Option<Owned> {
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    let w = wide(p.as_os_str());
    // SAFETY: the path is a NUL-ended wide string; no access is asked beyond the details.
    let h = unsafe { CreateFileW(w.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Owned(h))
}

/// What Rust's metadata tells of a file here: its size, rounded up to whole clusters, as
/// what it takes; one link, and no volume or number (those need the file opened: see
/// `identity`); its owner unknown, so it is never the administrators'.
pub fn meta(m: &Metadata) -> Meta {
    let t = |r: std::io::Result<std::time::SystemTime>| r.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let modified = t(m.modified());
    Meta {
        dev: 0,
        ino: 0,
        links: 1,
        bytes: if m.is_dir() { 0 } else { m.len().div_ceil(4096) * 4096 },
        modified,
        read: t(m.accessed()),
        changed: modified.and_then(|s| i64::try_from(s).ok()).unwrap_or(0),
        owner: NOBODY,
        others_write: true,
    }
}

/// A link to a file or a folder, whichever `original` is: Windows makes them apart, and
/// needs Developer Mode or an administrator for either.
pub fn symlink<P: AsRef<Path>, Q: AsRef<Path>>(original: P, link: Q) -> std::io::Result<()> {
    let (original, link) = (original.as_ref(), link.as_ref());
    let target = if original.is_absolute() { original.to_path_buf() } else { link.parent().unwrap_or(Path::new("")).join(original) };
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(original, link)
    } else {
        std::os::windows::fs::symlink_file(original, link)
    }
}

/// Nothing to do: sparekit's files are under `%LOCALAPPDATA%`, which only the user reads.
pub fn private(_: &mut OpenOptions) {}

/// Nothing to do, as for `private`.
pub fn only_mine(_: &Path, _: u32) {}

/// A path here is UTF-16; bytes from elsewhere (git, a URL) are UTF-8.
pub fn path_of(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn pid_alive(pid: i32) -> bool {
    use windows_sys::Win32::System::Threading::GetExitCodeProcess;
    if pid <= 0 {
        return false;
    }
    let Some(h) = open_process(pid) else {
        // SAFETY: reads this thread's last error.
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    };
    let mut code = 0u32;
    // SAFETY: the handle is open, and the call writes one number.
    let ok = unsafe { GetExitCodeProcess(h.0, &mut code) } != 0;
    // STILL_ACTIVE
    ok && code == 259
}

/// The SID of a token's user, as text.
fn sid_of(token: HANDLE) -> Option<String> {
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_USER};
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: the buffer is as long as said; the call fills it or fails.
    if unsafe { GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), buf.len() as u32, &mut len) } == 0 {
        return None;
    }
    // SAFETY: on success the buffer begins with a TOKEN_USER.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    sid_text(user.User.Sid)
}

/// A SID as text (`S-1-5-21-…`).
fn sid_text(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    if sid.is_null() {
        return None;
    }
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the SID is the system's; the text is freed below.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() {
        return None;
    }
    // SAFETY: the system gave a NUL-ended wide string.
    let s = unsafe {
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n))
    };
    // SAFETY: freed once, as the call says.
    unsafe { LocalFree(text.cast()) };
    Some(s)
}

/// Every process's session and user, as the system tells them without opening the process:
/// the user is None where it isn't told.
fn users() -> HashMap<i32, (u32, Option<String>)> {
    use windows_sys::Win32::System::RemoteDesktop::{WTSEnumerateProcessesExW, WTSFreeMemoryExW, WTSTypeProcessInfoLevel1, WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFO_EXW};
    // Every session.
    const WTS_ANY_SESSION: u32 = 0xFFFF_FFFE;
    let (mut level, mut list, mut n) = (1u32, std::ptr::null_mut::<u16>(), 0u32);
    // SAFETY: the system writes a list it owns and says how long it is; freed below.
    if unsafe { WTSEnumerateProcessesExW(WTS_CURRENT_SERVER_HANDLE, &mut level, WTS_ANY_SESSION, (&mut list as *mut *mut u16).cast(), &mut n) } == 0 || list.is_null() {
        return HashMap::new();
    }
    // SAFETY: level 1 is a list of `n` WTS_PROCESS_INFO_EXW.
    let all = unsafe { std::slice::from_raw_parts(list.cast::<WTS_PROCESS_INFO_EXW>(), n as usize) };
    let out = all.iter().map(|p| (p.ProcessId as i32, (p.SessionId, sid_text(p.pUserSid)))).collect();
    // SAFETY: the list given above, freed once.
    unsafe { WTSFreeMemoryExW(WTSTypeProcessInfoLevel1, list.cast(), n) };
    out
}

/// This user's SID, as text.
fn my_sid() -> Option<String> {
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: this process's own token, closed when `t` goes.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let t = Owned(token);
    sid_of(t.0)
}

fn uid_of_process(h: HANDLE) -> u32 {
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the process handle is open; the token is closed when `t` goes.
    if unsafe { OpenProcessToken(h, TOKEN_QUERY, &mut token) } == 0 {
        return NOBODY;
    }
    let t = Owned(token);
    sid_of(t.0).map(|s| fnv(s.as_bytes())).unwrap_or(NOBODY)
}

/// The user sparekit runs as.
pub fn uid() -> u32 {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the pseudo handle of this process needs no closing.
    uid_of_process(unsafe { GetCurrentProcess() })
}

/// Windows has no way to ask a program without a window to end (docs/windows.md), and
/// `can(Terminate)` says no: nothing calls this.
pub fn ask_to_end(_pid: i32) {}

/// The path in its one form (`winpath`). A path that isn't Unicode is left as it is.
pub fn one_form(p: PathBuf) -> PathBuf {
    match p.to_str() {
        Some(s) => PathBuf::from(super::winpath::one_form(s)),
        None => p,
    }
}

/// `p` is `dir` or inside it, folder by folder, whatever the spelling and the case.
pub fn inside(p: &Path, dir: &Path) -> bool {
    match (p.to_str(), dir.to_str()) {
        (Some(a), Some(b)) => super::winpath::inside(a, b),
        _ => p.starts_with(dir),
    }
}

/// Which file a path names now: its volume's serial, its index there, and when it was
/// made. Empty when nothing is there or it can't be opened. Links aren't followed.
pub fn identity(p: &Path) -> String {
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let Some(h) = open_file(p) else { return String::new() };
    // SAFETY: plain numbers, filled by the call.
    let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open.
    if unsafe { GetFileInformationByHandle(h.0, &mut i) } == 0 {
        return String::new();
    }
    let index = (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow);
    format!("{}:{index}:b{}", i.dwVolumeSerialNumber, ticks(i.ftCreationTime))
}

/// The last reading of every process's processor time, and when it was made.
type Reading = (HashMap<i32, (u64, u64)>, std::time::Instant);
static EARLIER: std::sync::Mutex<Option<Reading>> = std::sync::Mutex::new(None);
const APART: std::time::Duration = std::time::Duration::from_millis(500);

/// (made, processor time) of a process, in 100 ns.
fn times(h: HANDLE) -> Option<(u64, u64)> {
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut made, mut ended, mut kernel, mut user) = (z, z, z, z);
    // SAFETY: the handle is open; four times are written.
    (unsafe { GetProcessTimes(h, &mut made, &mut ended, &mut kernel, &mut user) } != 0).then(|| (ticks(made), ticks(kernel) + ticks(user)))
}

/// Every process's (made, processor time), for those that can be read.
fn all_times() -> HashMap<i32, (u64, u64)> {
    snapshot().unwrap_or_default().into_iter().filter_map(|(pid, _, _)| open_process(pid).and_then(|h| times(h.0)).map(|t| (pid, t))).collect()
}

/// (pid, parent, program's file name) of every process.
fn snapshot() -> Result<Vec<(i32, i32, String)>, String> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    // SAFETY: a snapshot of the process list, closed when `s` goes.
    let h = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if h == INVALID_HANDLE_VALUE {
        return Err(format!("the process list couldn't be read (error {})", unsafe { GetLastError() }));
    }
    let s = Owned(h);
    // SAFETY: plain numbers and a name, filled by the calls.
    let mut e: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut out = vec![];
    // SAFETY: the snapshot is open and the entry says its own size.
    let mut more = unsafe { Process32FirstW(s.0, &mut e) } != 0;
    while more {
        out.push((e.th32ProcessID as i32, e.th32ParentProcessID as i32, from_wide(&e.szExeFile)));
        // SAFETY: as above.
        more = unsafe { Process32NextW(s.0, &mut e) } != 0;
    }
    Ok(out)
}

/// A process's whole command line, as Windows keeps it for it.
fn command_line(h: HANDLE) -> Option<String> {
    use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
    use windows_sys::Win32::Foundation::UNICODE_STRING;
    // ProcessCommandLineInformation: a UNICODE_STRING followed by its text.
    const COMMAND_LINE: i32 = 60;
    let mut len = 0u32;
    // SAFETY: asks for the length only.
    unsafe { NtQueryInformationProcess(h, COMMAND_LINE, std::ptr::null_mut(), 0, &mut len) };
    if len == 0 || len > 1 << 20 {
        return None;
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: the buffer is as long as the system asked, and aligned for the string's header.
    if unsafe { NtQueryInformationProcess(h, COMMAND_LINE, buf.as_mut_ptr().cast(), len, &mut len) } < 0 {
        return None;
    }
    // SAFETY: on success the buffer begins with the string's header, pointing inside it.
    let s = unsafe { &*buf.as_ptr().cast::<UNICODE_STRING>() };
    if s.Buffer.is_null() {
        return None;
    }
    // SAFETY: `Length` bytes of text at `Buffer`, inside the buffer.
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(s.Buffer, usize::from(s.Length) / 2) }))
}

fn program_path(h: HANDLE) -> Option<String> {
    use windows_sys::Win32::System::Threading::{QueryFullProcessImageNameW, PROCESS_NAME_WIN32};
    let mut buf = vec![0u16; 32_768];
    let mut n = buf.len() as u32;
    // SAFETY: the buffer is as long as said.
    (unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) } != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

/// Every process, with how busy it is now: its processor time is read twice, `APART` or
/// more from each other, as on Linux. A process that can't be opened (the system's own,
/// another user's elevated one) is listed with its name, its parent and no user.
pub fn processes() -> Result<Vec<Process>, String> {
    let list = snapshot()?;
    let mut earlier = EARLIER.lock().unwrap_or_else(|e| e.into_inner());
    let (was, at) = match earlier.take().filter(|(_, at)| at.elapsed() >= APART) {
        Some(r) => r,
        None => {
            let r = (all_times(), std::time::Instant::now());
            std::thread::sleep(APART);
            r
        }
    };
    let gap = at.elapsed().as_secs_f64();
    let now = crate::util::now_secs();
    let users = users();
    let out = list
        .into_iter()
        .map(|(pid, ppid, file)| {
            let h = open_process(pid);
            let t = h.as_ref().and_then(|h| times(h.0));
            let name = h.as_ref().and_then(|h| program_path(h.0)).unwrap_or_else(|| file.clone());
            let command = h.as_ref().and_then(|h| command_line(h.0)).filter(|c| !c.is_empty()).unwrap_or_else(|| name.clone());
            let made = t.map(|t| t.0);
            let started = made.and_then(|m| secs(FILETIME { dwLowDateTime: m as u32, dwHighDateTime: (m >> 32) as u32 }));
            let cpu_100ns = t.map(|t| t.1).unwrap_or(0);
            let cpu = match (was.get(&pid), t) {
                // The same process both times: made at the same moment.
                (Some(&(m, before)), Some((m2, after))) if m == m2 && gap > 0.0 => (after.saturating_sub(before) as f64 / 1e7) / gap * 100.0,
                _ => 0.0,
            };
            Process {
                pid,
                ppid,
                uid: match users.get(&pid) {
                    Some((_, Some(sid))) => fnv(sid.as_bytes()),
                    _ => h.as_ref().map(|h| uid_of_process(h.0)).unwrap_or(NOBODY),
                },
                ended: false,
                contained: false,
                start: made.map(|m| m.to_string()).unwrap_or_default(),
                elapsed: started.map(|s| now.saturating_sub(s)).unwrap_or(0),
                cpu,
                cpu_secs: cpu_100ns as f64 / 1e7,
                tty: false,
                name,
                command,
            }
        })
        .collect();
    *earlier = (at.elapsed() < std::time::Duration::from_secs(60)).then_some((was, at));
    Ok(out)
}

/// Who works inside a folder: every process's working folder, program, modules and open
/// files, read as `winopen` says (docs/windows.md). The reading runs on a thread of its own:
/// one that hangs on a file (a network share that doesn't answer) is given up on, and the
/// answer is that nothing could be looked at.
pub fn open_files(only_cwd: bool) -> Result<Vec<Open>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_open(only_cwd));
    });
    let (list, handles) = rx.recv_timeout(std::time::Duration::from_secs(60)).map_err(|_| "reading the open files took more than a minute".to_string())?;
    super::winopen::assemble(list, handles, only_cwd)
}

/// One entry of the system's list of handles (SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX).
#[repr(C)]
#[derive(Clone, Copy)]
struct HandleEntry {
    object: usize,
    pid: usize,
    handle: usize,
    access: u32,
    backtrace: u16,
    type_index: u16,
    attributes: u32,
    reserved: u32,
}

/// Every handle of every process, from the system.
fn system_handles() -> Result<Vec<HandleEntry>, String> {
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    // SystemExtendedHandleInformation
    const EXTENDED_HANDLES: i32 = 64;
    const TOO_SMALL: i32 = 0xC000_0004_u32 as i32;
    let mut size = 4 << 20;
    loop {
        let mut buf = vec![0usize; size / std::mem::size_of::<usize>()];
        let mut ret = 0u32;
        // SAFETY: the buffer is as long as said, and aligned for the list.
        let st = unsafe { NtQuerySystemInformation(EXTENDED_HANDLES, buf.as_mut_ptr().cast(), size as u32, &mut ret) };
        if st == TOO_SMALL && size < 1 << 30 {
            size = (ret as usize + (1 << 20)).max(size * 2);
            continue;
        }
        if st < 0 {
            return Err(format!("the system's list of handles couldn't be read (status {st:#x})"));
        }
        let n = buf[0];
        let room = (buf.len() - 2) * std::mem::size_of::<usize>() / std::mem::size_of::<HandleEntry>();
        // SAFETY: after a count and a reserved word, `n` entries, inside the buffer.
        let entries = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(2).cast::<HandleEntry>(), n.min(room)) };
        return Ok(entries.to_vec());
    }
}

/// The type number Windows gives files on this machine: that of a file this process opens.
fn file_type_index(all: &[HandleEntry], me: usize, handle: usize) -> Option<u16> {
    all.iter().find(|e| e.pid == me && e.handle == handle).map(|e| e.type_index)
}

/// Read `n` bytes of another process's memory at `at`.
fn peek(h: HANDLE, at: u64, n: usize) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    let mut buf = vec![0u8; n];
    let mut got = 0usize;
    // SAFETY: reads into a buffer as long as asked; the address is the other process's.
    (unsafe { ReadProcessMemory(h, at as usize as *const _, buf.as_mut_ptr().cast(), n, &mut got) } != 0 && got == n).then_some(buf)
}

/// A process's working folder, from its own memory: its PEB, its process parameters, their
/// `CurrentDirectory`. A 32-bit process (WOW64) has its own 32-bit copy, read instead.
fn working_folder(h: HANDLE) -> Option<String> {
    use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
    let u16s = |b: Vec<u8>| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    let mut wow = 0usize;
    // SAFETY: ProcessWow64Information writes one pointer-sized number.
    if unsafe { NtQueryInformationProcess(h, 26, (&mut wow as *mut usize).cast(), std::mem::size_of::<usize>() as u32, std::ptr::null_mut()) } < 0 {
        return None;
    }
    if wow != 0 {
        // PEB32: ProcessParameters at 0x10; there, CurrentDirectory's UNICODE_STRING32 at 0x24.
        let params = u32::from_le_bytes(peek(h, wow as u64 + 0x10, 4)?.try_into().ok()?);
        let s = peek(h, u64::from(params) + 0x24, 8)?;
        let (len, at) = (u16::from_le_bytes([s[0], s[1]]) as usize, u32::from_le_bytes(s[4..8].try_into().ok()?));
        return (len > 0).then(|| peek(h, u64::from(at), len)).flatten().map(u16s);
    }
    // PROCESS_BASIC_INFORMATION: six pointer-sized fields, the PEB's address the second.
    let mut pbi = [0usize; 6];
    // SAFETY: ProcessBasicInformation writes the six fields.
    if unsafe { NtQueryInformationProcess(h, 0, pbi.as_mut_ptr().cast(), std::mem::size_of_val(&pbi) as u32, std::ptr::null_mut()) } < 0 {
        return None;
    }
    // PEB: ProcessParameters at 0x20; there, CurrentDirectory's UNICODE_STRING at 0x38.
    let params = u64::from_le_bytes(peek(h, pbi[1] as u64 + 0x20, 8)?.try_into().ok()?);
    let s = peek(h, params + 0x38, 16)?;
    let (len, at) = (u16::from_le_bytes([s[0], s[1]]) as usize, u64::from_le_bytes(s[8..16].try_into().ok()?));
    (len > 0).then(|| peek(h, at, len)).flatten().map(u16s)
}

/// The modules a process loaded, by their files: a native addon in `node_modules` is one.
fn modules(h: HANDLE) -> Option<Vec<String>> {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::ProcessStatus::{K32EnumProcessModulesEx, K32GetModuleFileNameExW, LIST_MODULES_ALL};
    let mut mods: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
    loop {
        let mut need = 0u32;
        let size = (mods.len() * std::mem::size_of::<HMODULE>()) as u32;
        // SAFETY: the array is as long as said.
        if unsafe { K32EnumProcessModulesEx(h, mods.as_mut_ptr(), size, &mut need, LIST_MODULES_ALL) } == 0 {
            return None;
        }
        if need <= size {
            mods.truncate(need as usize / std::mem::size_of::<HMODULE>());
            break;
        }
        mods = vec![std::ptr::null_mut(); need as usize / std::mem::size_of::<HMODULE>() + 64];
    }
    let mut buf = vec![0u16; 32_768];
    Some(
        mods.iter()
            .filter_map(|&m| {
                // SAFETY: the buffer is as long as said; a module that went away gives 0.
                let n = unsafe { K32GetModuleFileNameExW(h, m, buf.as_mut_ptr(), buf.len() as u32) };
                (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
            })
            .collect(),
    )
}

/// The files a process's handles name: each file handle is copied into this process and
/// asked its path. Only files on a disk are asked: a pipe's name can make the asking hang.
/// None when a handle couldn't be copied for another reason than its having been closed.
fn handle_files(h: HANDLE, handles: &[HandleEntry], file_type: u16) -> Option<Vec<(String, String)>> {
    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, ERROR_INVALID_HANDLE, ERROR_NOT_SUPPORTED};
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, GetFinalPathNameByHandleW, FILE_TYPE_DISK};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut out = vec![];
    let mut buf = vec![0u16; 32_768];
    for e in handles.iter().filter(|e| e.type_index == file_type) {
        let mut dup: HANDLE = std::ptr::null_mut();
        // SAFETY: copies a handle of the other process into this one; closed when `d` goes.
        if unsafe { DuplicateHandle(h, e.handle as HANDLE, GetCurrentProcess(), &mut dup, 0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
            // SAFETY: reads this thread's last error.
            match unsafe { GetLastError() } {
                ERROR_INVALID_HANDLE | ERROR_NOT_SUPPORTED => continue,
                _ => return None,
            }
        }
        let d = Owned(dup);
        // SAFETY: the copy is open.
        if unsafe { GetFileType(d.0) } != FILE_TYPE_DISK {
            continue;
        }
        // SAFETY: the buffer is as long as said; 0 is the path with its drive letter.
        let n = unsafe { GetFinalPathNameByHandleW(d.0, buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
        if n > 0 && n < buf.len() {
            out.push((format!("{:#x}", e.handle), String::from_utf16_lossy(&buf[..n])));
        }
    }
    Some(out)
}

/// Windows protects the process: a protected process (PPL), which only a program signed by
/// Microsoft or an antivirus maker can be. Asked of Windows itself, never told by a name.
fn protected(pid: i32) -> bool {
    use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
    // ProcessProtectionInformation: one byte, PS_PROTECTION; 0 is not protected.
    const PROTECTION: i32 = 61;
    let Some(h) = open_process(pid) else { return false };
    let mut level = 0u8;
    // SAFETY: the handle is open; one byte is written.
    let st = unsafe { NtQueryInformationProcess(h.0, PROTECTION, (&mut level as *mut u8).cast(), 1, std::ptr::null_mut()) };
    st >= 0 && level != 0
}

/// What can be read of every process, and whether the handle list could be read.
fn read_open(only_cwd: bool) -> (Result<Vec<super::winopen::Seen>, String>, Result<(), String>) {
    use super::winopen::{Seen, Whose};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};
    let list = match snapshot() {
        Ok(l) => l,
        Err(e) => return (Err(e), Ok(())),
    };
    let users = users();
    let Some(me_sid) = my_sid() else { return (Err("this user couldn't be told".into()), Ok(())) };
    // SAFETY: plain numbers.
    let me = unsafe { GetCurrentProcessId() };
    let mut my_session = 0u32;
    // SAFETY: writes one number.
    unsafe { ProcessIdToSessionId(me, &mut my_session) };
    // The handle list, and the type number of files, from a file this process holds open
    // while the list is made.
    let (mut by_pid, mut handles_read): (HashMap<usize, Vec<HandleEntry>>, Result<(), String>) = (HashMap::new(), Ok(()));
    let mut file_type = 0u16;
    if !only_cwd {
        let probe = std::env::current_exe().and_then(std::fs::File::open);
        match (probe, system_handles()) {
            (Ok(f), Ok(all)) => match file_type_index(&all, me as usize, f.as_raw_handle() as usize) {
                Some(t) => {
                    file_type = t;
                    for e in all.into_iter().filter(|e| e.type_index == t) {
                        by_pid.entry(e.pid).or_default().push(e);
                    }
                }
                None => handles_read = Err("files couldn't be told apart in it".into()),
            },
            (Err(e), _) => handles_read = Err(e.to_string()),
            (_, Err(e)) => handles_read = Err(e),
        }
    }
    let mut out = vec![];
    for (pid, _, file) in list {
        // The idle process and the kernel's own: no folder, no user's files.
        if pid <= 4 {
            continue;
        }
        let whose = match users.get(&pid) {
            Some((_, Some(sid))) if *sid == me_sid => Whose::Mine,
            Some((_, Some(_))) => Whose::Others,
            Some((s, None)) if *s == my_session => Whose::Unknown,
            Some((_, None)) => Whose::Others,
            // Started after the list was made: whose it is is asked of it.
            None => match open_process(pid).map(|h| uid_of_process(h.0)) {
                Some(u) if u == fnv(me_sid.as_bytes()) => Whose::Mine,
                Some(NOBODY) | None => Whose::Unknown,
                Some(_) => Whose::Others,
            },
        };
        if whose == Whose::Others {
            continue;
        }
        // SAFETY: asks for a handle to read the process; null when it can't be had.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE, 0, pid as u32) };
        let h = (!raw.is_null()).then_some(Owned(raw));
        let cwd = h.as_ref().and_then(|h| working_folder(h.0)).ok_or(());
        let files = if only_cwd {
            Ok(vec![])
        } else {
            h.as_ref()
                .and_then(|h| {
                    let mut f: Vec<(String, String)> = program_path(h.0).map(|p| ("txt".to_string(), p)).into_iter().collect();
                    f.extend(modules(h.0)?.into_iter().map(|m| ("mem".to_string(), m)));
                    f.extend(handle_files(h.0, by_pid.get(&(pid as usize)).map(Vec::as_slice).unwrap_or(&[]), file_type)?);
                    Some(f)
                })
                .ok_or(())
        };
        // A part that couldn't be read: still there a moment later, or ended (and holding nothing).
        let running = (cwd.is_ok() && files.is_ok()) || (0..5).all(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            pid_alive(pid)
        });
        let protected = (cwd.is_err() || files.is_err()) && protected(pid);
        out.push(Seen { pid, whose, name: file, running, protected, cwd, files });
    }
    (Ok(out), handles_read)
}

/// Every TCP socket, IPv4 and IPv6, with the process that holds it.
pub fn sockets() -> Result<Vec<Socket>, String> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL};
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    // MIB_TCP_STATE_LISTEN
    const LISTEN: u32 = 2;
    let table = |family: u32| -> Result<Vec<u8>, String> {
        let mut len = 0u32;
        // SAFETY: asks for the size only.
        unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut len, 0, family, TCP_TABLE_OWNER_PID_ALL, 0) };
        let mut buf = vec![0u8; len as usize + 4096];
        let mut len = buf.len() as u32;
        // SAFETY: the buffer is as long as said.
        match unsafe { GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut len, 0, family, TCP_TABLE_OWNER_PID_ALL, 0) } {
            0 => Ok(buf),
            e => Err(format!("the TCP sockets couldn't be read (error {e})")),
        }
    };
    let port = |p: u32| u16::from_be(p as u16);
    let mut out = vec![];
    let v4 = table(u32::from(AF_INET))?;
    let n = u32::from_ne_bytes(v4[0..4].try_into().unwrap_or_default()) as usize;
    for i in 0..n {
        let at = 4 + i * std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        if at + std::mem::size_of::<MIB_TCPROW_OWNER_PID>() > v4.len() {
            break;
        }
        // SAFETY: inside the buffer, one row after the count.
        let r = unsafe { std::ptr::read_unaligned(v4.as_ptr().add(at).cast::<MIB_TCPROW_OWNER_PID>()) };
        let ip = |a: u32| std::net::Ipv4Addr::from(u32::from_be(a));
        let local = format!("{}:{}", ip(r.dwLocalAddr), port(r.dwLocalPort));
        let (name, connected) = if r.dwState == LISTEN { (local.replace("0.0.0.0:", "*:"), false) } else { (format!("{local}->{}:{}", ip(r.dwRemoteAddr), port(r.dwRemotePort)), true) };
        out.push(Socket { pid: r.dwOwningPid as i32, name, connected });
    }
    let v6 = table(u32::from(AF_INET6))?;
    let n = u32::from_ne_bytes(v6[0..4].try_into().unwrap_or_default()) as usize;
    for i in 0..n {
        let at = 4 + i * std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
        if at + std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>() > v6.len() {
            break;
        }
        // SAFETY: inside the buffer, one row after the count.
        let r = unsafe { std::ptr::read_unaligned(v6.as_ptr().add(at).cast::<MIB_TCP6ROW_OWNER_PID>()) };
        let ip = |a: [u8; 16]| std::net::Ipv6Addr::from(a);
        let local = format!("[{}]:{}", ip(r.ucLocalAddr), port(r.dwLocalPort));
        let (name, connected) = if r.dwState == LISTEN { (local.replace("[::]:", "*:"), false) } else { (format!("{local}->[{}]:{}", ip(r.ucRemoteAddr), port(r.dwRemotePort)), true) };
        out.push(Socket { pid: r.dwOwningPid as i32, name, connected });
    }
    Ok(out)
}

/// The processes the service manager runs.
pub fn services() -> Result<HashSet<i32>, String> {
    use windows_sys::Win32::System::Services::{CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW, SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_WIN32};
    // SAFETY: opens the local service manager to list; closed below.
    let m = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if m.is_null() {
        return Err(format!("the service manager couldn't be asked (error {})", unsafe { GetLastError() }));
    }
    let mut out = HashSet::new();
    let mut buf = vec![0u64; 64 * 1024];
    let mut resume = 0u32;
    loop {
        let (mut need, mut n) = (0u32, 0u32);
        // SAFETY: the buffer is as long as said, and aligned for the entries.
        let ok = unsafe { EnumServicesStatusExW(m, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need, &mut n, &mut resume, std::ptr::null()) } != 0;
        // SAFETY: `n` entries were written at the start of the buffer.
        let entries = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), n as usize) };
        out.extend(entries.iter().map(|e| e.ServiceStatusProcess.dwProcessId as i32).filter(|&p| p > 0));
        // ERROR_MORE_DATA: 234
        if ok || unsafe { GetLastError() } != 234 {
            break;
        }
    }
    // SAFETY: opened above.
    unsafe { CloseServiceHandle(m) };
    Ok(out)
}

/// What a process holds in RAM (its working set), and the rest of its private memory.
pub fn memory(pid: i32) -> Mem {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    let Some(h) = open_process(pid) else { return Mem::default() };
    // SAFETY: plain numbers, filled by the call.
    let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: the handle is open and the struct says its own size.
    if unsafe { GetProcessMemoryInfo(h.0, (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), c.cb) } == 0 {
        return Mem::default();
    }
    Mem { ram: c.WorkingSetSize as u64, swapped: (c.PrivateUsage as u64).saturating_sub(c.WorkingSetSize as u64) }
}

pub fn memory_of_all() -> Option<Vec<super::Share>> {
    let all: Vec<super::Share> = snapshot().ok()?.into_iter().map(|(pid, _, _)| (pid, memory(pid))).filter(|(_, m)| m.ram > 0).map(|(pid, m)| super::Share { pid, ram: m.ram, compressed: None, swap: None }).collect();
    (!all.is_empty()).then_some(all)
}

pub fn memory_now() -> Option<Memory> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain numbers, filled by the call.
    let mut s: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    s.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: the struct says its own size.
    if unsafe { GlobalMemoryStatusEx(&mut s) } == 0 {
        return None;
    }
    let names: Vec<String> = processes().unwrap_or_default().into_iter().map(|p| p.name).collect();
    Some(Memory {
        total_bytes: s.ullTotalPhys,
        used_bytes: s.ullTotalPhys.saturating_sub(s.ullAvailPhys),
        free_bytes: s.ullAvailPhys,
        // The page file's use beyond the RAM: what the system has committed and can't hold.
        swap_used_bytes: (s.ullTotalPageFile.saturating_sub(s.ullAvailPageFile)).saturating_sub(s.ullTotalPhys.saturating_sub(s.ullAvailPhys)),
        swap_total_bytes: s.ullTotalPageFile.saturating_sub(s.ullTotalPhys),
        vms: crate::memory::vms(&names.join("\n")),
        ..Memory::default()
    })
}

/// A value from the registry, under HKEY_LOCAL_MACHINE, as text.
fn registry(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let (k, v) = (wide(OsStr::new(key)), wide(OsStr::new(value)));
    let mut buf = vec![0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: the buffer is as long as said, in bytes.
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    (r == 0).then(|| from_wide(&buf))
}

/// The 16 bytes that are this computer: the `MachineGuid` Windows made when it was installed.
pub fn computer() -> Option<[u8; 16]> {
    let hex: String = registry(r"SOFTWARE\Microsoft\Cryptography", "MachineGuid")?.chars().filter(char::is_ascii_hexdigit).collect();
    if hex.len() != 32 {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    (id != [0u8; 16]).then_some(id)
}

pub fn os_version() -> Option<String> {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = registry(key, "CurrentBuild")?;
    // Windows 11 still says "Windows 10" in ProductName: the build tells them apart.
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { "Windows 11" } else { "Windows 10" };
    Some(match registry(key, "DisplayVersion") {
        Some(v) => format!("{name} {v} (build {build})"),
        None => format!("{name} (build {build})"),
    })
}

/// (free, full size) of the volume `path` is on.
pub fn disk_bytes(path: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = wide(path.as_os_str());
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: the path is a NUL-ended wide string; two numbers are written.
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) } != 0).then_some((free, total))
}

pub fn list_in_full(_: &Path, _: bool) -> Option<Vec<crate::list::Entry>> {
    None
}

/// The bytes a file takes on the disk. NTFS shares no blocks between files; ReFS can (a
/// Dev Drive's clones), and there what a removal frees stays unknown.
pub fn private_bytes(p: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, GetVolumeInformationW, GetVolumePathNameW};
    let w = wide(p.as_os_str());
    let mut root = vec![0u16; 1024];
    let mut fs = vec![0u16; 64];
    // SAFETY: the buffers are as long as said.
    let known = unsafe { GetVolumePathNameW(w.as_ptr(), root.as_mut_ptr(), root.len() as u32) } != 0
        && unsafe { GetVolumeInformationW(root.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) } != 0;
    if !known || from_wide(&fs) != "NTFS" {
        return None;
    }
    if std::fs::symlink_metadata(p).ok()?.is_dir() {
        return Some(0);
    }
    let mut high = 0u32;
    // SAFETY: as above; a size of all ones with an error set is a failure.
    let low = unsafe { GetCompressedFileSizeW(w.as_ptr(), &mut high) };
    if low == u32::MAX && unsafe { GetLastError() } != 0 {
        return None;
    }
    Some(((u64::from(high) << 32) | u64::from(low)).div_ceil(4096) * 4096)
}

pub fn plist(_: &Path, _: &str, _: &str) -> Option<String> {
    None
}

/// Volume Shadow Copies can hold deleted files' space; they aren't counted yet.
pub fn local_snapshots() -> usize {
    0
}

/// No dialog yet (it comes with the app's step): a removal the client can't ask about refuses.
pub fn has_alert(_any_screen: bool) -> bool {
    false
}

pub fn alert(_any_screen: bool, _title: &str, _text: &str, _no: &str, _yes: &str) -> bool {
    false
}

/// `explorer` opens a folder or a link in whatever the user chose for it.
fn explorer(what: &OsStr) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashes up.
    let _ = std::process::Command::new("explorer").arg(what).creation_flags(0x0800_0000).stdin(std::process::Stdio::null()).spawn();
}

pub fn show(folder: &Path) {
    explorer(folder.as_os_str());
}

pub fn open(what: &str) {
    explorer(OsStr::new(what));
}

/// Not yet: there is no way here to give a text to paste.
pub fn copy(_text: &str) -> bool {
    false
}

fn local_app_data(home: &Path) -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(r"AppData\Local"))
}

fn app_data(home: &Path) -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(r"AppData\Roaming"))
}

pub fn state_dir(home: &Path) -> PathBuf {
    local_app_data(home).join("sparekit")
}

pub fn temp() -> PathBuf {
    std::env::temp_dir()
}

/// A place under the home folder: `{app}` where programs keep their data (`%APPDATA%`),
/// `{caches}` and `{data}` what they can make again and what tools put beside it
/// (`%LOCALAPPDATA%`).
pub fn place(home: &Path, p: &str) -> PathBuf {
    let join = |base: PathBuf, rest: &str| match rest.trim_start_matches(['/', '\\']) {
        "" => base,
        rest => base.join(rest),
    };
    if let Some(rest) = p.strip_prefix("{app}") {
        return join(app_data(home), rest);
    }
    for token in ["{caches}", "{data}"] {
        if let Some(rest) = p.strip_prefix(token) {
            return join(local_app_data(home), rest);
        }
    }
    home.join(p)
}

/// The Recycle Bin isn't a folder to move into: there is no trash here until stage 9.3, and
/// `can(Trash)` says no, so nothing goes to sparekit's own either.
pub fn places(home: &Path) -> Places {
    Places {
        trash: recycle_bin(),
        android_sdk: local_app_data(home).join(r"Android\Sdk"),
        xcode: None,
        ios_backups: None,
        simctl: None,
        vm_dirs: vec![],
        cache_dirs: vec![],
        rustup: vec![],
        work_folders: vec![r"source\repos", "Developer", "Projects", "projects", "code", "src"],
    }
}

/// This user's Recycle Bin on the system's drive, `C:\$Recycle.Bin\<SID>`. Windows makes it
/// at the first thing put in the bin: until then there is none, and what sparekit removes
/// waits in its own folder. It isn't made here: Windows gives it its own permissions.
fn recycle_bin() -> Option<PathBuf> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    Some(PathBuf::from(format!(r"{drive}\$Recycle.Bin\{}", my_sid()?)))
}

/// The name a thing takes in the trash: in the Recycle Bin `$R` and six, as Windows names
/// it (`winbin`); in sparekit's own folder its own name, and a number after it when taken.
pub fn in_trash(dir: &Path, name: &str, n: u32) -> String {
    if super::winbin::is_bin(&dir.to_string_lossy()) {
        let seed = fnv(format!("{name}|{n}|{}|{:?}", std::process::id(), std::time::SystemTime::now()).as_bytes());
        return super::winbin::name_in_bin(name, u64::from(seed) << 32 | u64::from(fnv(name.as_bytes()) ^ n));
    }
    if n <= 1 {
        name.to_string()
    } else {
        format!("{name} {n}")
    }
}

/// A note Windows keeps among the things in the bin.
pub fn trash_note(name: &str) -> bool {
    super::winbin::is_note(name)
}

/// The note beside a thing moved into the Recycle Bin, as Windows writes it: with it Explorer
/// lists the thing and can put it back. A file's size is told; a folder's is 0, which only
/// the bin's size column shows.
pub fn trashed(from: &Path, to: &Path) {
    let Some(note) = super::winbin::note_of(&to.to_string_lossy()) else { return };
    let size = std::fs::symlink_metadata(to).ok().filter(|m| m.is_file()).map_or(0, |m| m.len());
    let _ = std::fs::write(note, super::winbin::note(&from.to_string_lossy(), size, crate::util::now_secs()));
}

/// The note goes when the thing is moved back.
pub fn untrashed(to: &Path) {
    if let Some(note) = super::winbin::note_of(&to.to_string_lossy()) {
        let _ = std::fs::remove_file(note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder goes into a made-up Recycle Bin under a name as Windows gives it, with the
    /// note Explorer reads beside it, and comes back with the note gone. The real bin is
    /// this user's, on the system's drive.
    #[test]
    fn a_folder_goes_into_the_bin_with_its_note_and_comes_back() {
        let tmp = tempfile::tempdir().unwrap();
        let sid = my_sid().expect("this user's SID");
        let real = places(tmp.path()).trash.expect("the bin's place");
        assert!(super::super::winbin::is_bin(&real.to_string_lossy()) && real.ends_with(&sid), "{real:?}");
        let bin = tmp.path().join("$Recycle.Bin").join(&sid);
        std::fs::create_dir_all(&bin).unwrap();
        let from = tmp.path().join("repo").join("node_modules");
        std::fs::create_dir_all(from.join("x")).unwrap();
        std::fs::write(from.join("x").join("a.js"), "1").unwrap();
        let name = in_trash(&bin, "node_modules", 1);
        assert!(name.starts_with("$R") && name.len() == 8, "{name}");
        assert_ne!(in_trash(&bin, "node_modules", 2), name);
        assert_eq!(in_trash(tmp.path(), "node_modules", 2), "node_modules 2", "sparekit's own folder");
        let to = bin.join(&name);
        std::fs::rename(&from, &to).unwrap();
        trashed(&from, &to);
        let note = bin.join(format!("$I{}", &name[2..]));
        let b = std::fs::read(&note).expect("the note beside it");
        let path: String = String::from_utf16_lossy(&b[28..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        assert_eq!(path.trim_end_matches('\0'), super::super::winpath::one_form(&from.to_string_lossy()));
        assert!(trash_note(&format!("$I{}", &name[2..])) && !trash_note(&name));
        std::fs::rename(&to, &from).unwrap();
        untrashed(&to);
        assert!(!note.exists() && from.join("x").join("a.js").exists());
    }

    /// The parts that need no made-up machine: the user, the computer, a path's identity.
    #[test]
    fn the_user_the_computer_and_a_file_are_read() {
        assert_ne!(uid(), NOBODY);
        assert!(computer().is_some());
        assert!(os_version().is_some_and(|v| v.starts_with("Windows")));
        let t = std::env::temp_dir().join(format!("sparekit-identity-{}", std::process::id()));
        std::fs::write(&t, "x").unwrap();
        let a = identity(&t);
        assert!(!a.is_empty());
        std::fs::remove_file(&t).unwrap();
        std::fs::write(&t, "x").unwrap();
        assert_ne!(identity(&t), a, "made again, another file");
        std::fs::remove_file(&t).unwrap();
        assert_eq!(identity(&t), "");
        assert!(one_form(PathBuf::from(r"\\?\C:\x\")) == Path::new(r"C:\x"));
        assert!(inside(Path::new(r"c:\X\y"), Path::new("C:/x")));
    }
}
