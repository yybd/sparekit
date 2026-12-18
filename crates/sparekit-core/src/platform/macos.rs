//! macOS: what only it answers this way. Its programs (`ps`, `lsof`, `launchctl`, `plutil`,
//! `tmutil`, `sw_vers`, `osascript`, `open`), and its calls for the disk, this computer and
//! memory. What a folder holds, in bulk, is in `macos_files`.

use super::Mem;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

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


/// Every process, one a line, with these `ps` columns. Err when `ps` can't run or fails.
pub fn ps(columns: &str) -> Result<String, String> {
    let out = Command::new("ps").args(["-axww", "-o", columns]).env("LC_ALL", "C").output().map_err(|e| format!("ps: {e}"))?;
    if !out.status.success() {
        return Err("ps failed".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `lsof` can hang on a network disk that went away.
const LSOF_LIMIT: Duration = Duration::from_secs(60);

/// The files processes have open, as `lsof -F pcfn` prints them; `which` narrows it.
pub fn open_files(which: &[&str]) -> Result<String, String> {
    let (status, text) = crate::util::run_within(Command::new("lsof").args(["-n", "-P", "-w"]).args(which).args(["-F", "pcfn"]), LSOF_LIMIT)
        .map_err(|e| format!("lsof: {e}"))?;
    // lsof exits 1 when some processes can't be read; the rest is still good. With no exit
    // code it was ended in the middle, and what it printed is not the whole list.
    if status.code().is_none() {
        return Err("lsof was ended before it finished".into());
    }
    if text.trim().is_empty() {
        return Err("lsof listed no processes".into());
    }
    Ok(text)
}

/// Who listens on the network, as `lsof -F pnT` prints it.
pub fn listening() -> Result<String, String> {
    text_of("lsof", &["-n", "-P", "-w", "-iTCP", "-F", "pnT"])
}

/// What the system itself keeps running, as `launchctl list` prints it.
pub fn services() -> Result<String, String> {
    text_of("launchctl", &["list"])
}

fn text_of(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).env("LC_ALL", "C").output().map_err(|e| format!("{cmd}: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// One value of a property list: `how` is `raw` or `json`.
pub fn plist(plist: &Path, key: &str, how: &str) -> Option<String> {
    let out = Command::new("plutil").args(["-extract", key, how, "-o", "-"]).arg(plist).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// How many local snapshots Time Machine keeps on the data volume; 0 when it can't say.
/// `tmutil` waits for a system service and has been seen waiting for good, so it gets a
/// limit: this is a remark under the total, and no scan should stop for it.
pub fn local_snapshots() -> usize {
    let mut c = Command::new("tmutil");
    c.args(["listlocalsnapshots", "/System/Volumes/Data"]);
    crate::util::output_within(&mut c, Duration::from_secs(10))
        .map(|s| s.lines().filter(|l| l.trim_start().starts_with("com.apple.TimeMachine.")).count())
        .unwrap_or(0)
}

/// The system's version, as it names itself.
pub fn os_version() -> Option<String> {
    let os = Command::new("sw_vers").arg("-productVersion").output().ok().filter(|o| o.status.success());
    os.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|v| !v.is_empty() && v.len() < 20)
}

/// (free, full size) of the volume `path` is on.
pub fn disk_bytes(path: &Path) -> Option<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the struct is plain numbers, and the call fills it or fails.
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)]
    Some((s.f_bavail as u64 * s.f_bsize as u64, s.f_blocks as u64 * s.f_bsize as u64))
}

/// The 16 bytes that are this computer. None when the system won't say.
pub fn computer() -> Option<[u8; 16]> {
    let mut id = [0u8; 16];
    let wait = libc::timespec { tv_sec: 2, tv_nsec: 0 };
    // SAFETY: `id` is the 16 bytes the call fills, and `wait` outlives it.
    (unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } == 0 && id != [0u8; 16]).then_some(id)
}

/// One process's memory. Zero when it can't be read.
pub fn memory(pid: i32) -> Mem {
    // SAFETY: the struct is plain numbers, and the call fills it or fails.
    unsafe {
        let mut r: libc::rusage_info_v2 = std::mem::zeroed();
        let ok = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&mut r as *mut libc::rusage_info_v2).cast());
        if ok != 0 {
            return Mem::default();
        }
        // The resident size counts pages shared with other programs too: the RAM given back
        // is at most this.
        let ram = r.ri_resident_size;
        Mem { ram, swapped: r.ri_phys_footprint.saturating_sub(ram) }
    }
}

/// A system alert with two buttons; true only when the person pressed `yes`. The words go
/// in as arguments, never as script.
pub fn alert(title: &str, text: &str, no: &str, yes: &str) -> bool {
    let script = "on run argv\n\
        set r to display alert (item 1 of argv) message (item 2 of argv) as critical \
        buttons {item 3 of argv, item 4 of argv} default button 1 cancel button 1 giving up after 600\n\
        if gave up of r then return \"\"\n\
        return button returned of r\n\
        end run";
    let out = Command::new("/usr/bin/osascript").args(["-e", script, "--", title, text, no, yes]).output();
    matches!(out, Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim_end_matches('\n') == yes)
}

/// Show a folder to the person, in the system's file manager.
pub fn show(folder: &Path) {
    let _ = Command::new("/usr/bin/open").arg(folder).status();
}


// ---- The machine's memory, from the kernel.

use crate::memory::{split, vms, Memory, Pages};

/// The machine's memory now. None when the kernel couldn't be asked.
pub fn memory_now() -> Option<Memory> {
    let total: u64 = sysctl(c"hw.memsize")?;
    let mut m = split(total, page_size()?, &pages()?);
    m.swap_used_bytes = sysctl::<libc::xsw_usage>(c"vm.swapusage").map_or(0, |s| s.xsu_used);
    m.vms = ps("comm=").map(|l| vms(&l)).unwrap_or_default();
    m.pressure = match sysctl::<i32>(c"kern.memorystatus_vm_pressure_level") {
        Some(1) => "normal",
        Some(2) => "warning",
        Some(4) => "critical",
        _ => "",
    }
    .into();
    Some(m)
}

/// One fixed-size value. `T` must be plain numbers: the kernel fills its bytes.
fn sysctl<T: Copy>(name: &std::ffi::CStr) -> Option<T> {
    let mut len = std::mem::size_of::<T>();
    // SAFETY: the buffer is `len` bytes long, and is read only when all of it was filled.
    unsafe {
        let mut v = std::mem::MaybeUninit::<T>::zeroed();
        let r = libc::sysctlbyname(name.as_ptr(), v.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0);
        (r == 0 && len == std::mem::size_of::<T>()).then(|| v.assume_init())
    }
}

fn page_size() -> Option<u64> {
    // SAFETY: sysconf only reads a setting.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok().filter(|n| *n > 0)
}

fn pages() -> Option<Pages> {
    use std::sync::OnceLock;
    // Each mach_host_self call adds a reference to the port, so it is asked for once.
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    #[allow(deprecated)] // libc points to the mach2 crate; one call isn't worth a dependency.
    // SAFETY: the struct is plain numbers, and `count` says how long it is.
    unsafe {
        let host = *HOST.get_or_init(|| libc::mach_host_self());
        let mut s: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let r = libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut s).cast(), &mut count);
        (r == libc::KERN_SUCCESS).then(|| Pages {
            wired: s.wire_count.into(),
            compressor: s.compressor_page_count.into(),
            internal: s.internal_page_count.into(),
            external: s.external_page_count.into(),
            purgeable: s.purgeable_count.into(),
        })
    }
}

/// Where sparekit keeps its own files, when nothing says otherwise.
pub fn state_dir(home: &Path) -> std::path::PathBuf {
    home.join("Library/Application Support/sparekit")
}
