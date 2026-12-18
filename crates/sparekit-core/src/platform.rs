//! Everything sparekit asks of the system it runs on, in one place: today that is macOS.
//! Nothing here decides anything. A second system is a second file of the same questions,
//! and what the questions have in common is settled then, not before.
//!
//! Three more files speak to the system directly, each one whole task that is the system's
//! own: `list` and `size` (what a folder takes on disk), `memory` (what is in use), and
//! `trash`. A tool that belongs to someone else (`git`, `xcrun simctl`, `rustup`) is not the
//! system: it is run by the code that knows it. A test below holds the line.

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

/// The 16 bytes that are this computer. None when the system won't say.
pub fn computer() -> Option<[u8; 16]> {
    let mut id = [0u8; 16];
    let wait = libc::timespec { tv_sec: 2, tv_nsec: 0 };
    // SAFETY: `id` is the 16 bytes the call fills, and `wait` outlives it.
    (unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } == 0 && id != [0u8; 16]).then_some(id)
}

/// A process's memory: what it holds in RAM now, and the rest of its footprint, which macOS
/// has compressed or put in swap. Ending it gives back the first as RAM; the second only
/// shrinks the compressor and the swap. Zero when the process can't be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mem {
    pub ram: u64,
    pub swapped: u64,
}

impl std::ops::Add for Mem {
    type Output = Mem;
    fn add(self, o: Mem) -> Mem {
        Mem { ram: self.ram + o.ram, swapped: self.swapped + o.swapped }
    }
}

impl std::iter::Sum for Mem {
    fn sum<I: Iterator<Item = Mem>>(it: I) -> Mem {
        it.fold(Mem::default(), |a, b| a + b)
    }
}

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

/// Ask a process to end. It is asked, never killed: the caller has just seen that this pid,
/// above 1, is the user's own and is the process it means.
pub fn ask_to_end(pid: i32) {
    // SAFETY: sends a signal to a pid the caller checked.
    unsafe { libc::kill(pid, libc::SIGTERM) };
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

#[cfg(test)]
mod tests {
    /// The system's own programs are run from this file only, and its calls are made from
    /// this file and the three named above: a second system has one place to be written in.
    #[test]
    fn the_system_is_asked_from_one_place() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let programs = ["ps", "lsof", "plutil", "tmutil", "sw_vers", "launchctl", "sqlite3", "osascript", "open", "/usr/bin/osascript", "/usr/bin/open"];
        let calls = ["platform.rs", "list.rs", "size.rs", "memory.rs", "trash.rs"];
        let mut files = vec![];
        let mut dirs = vec![src.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { dirs.push(p) } else if p.extension().is_some_and(|x| x == "rs") { files.push(p) }
            }
        }
        assert!(files.len() > 30);
        for f in files {
            let name = f.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&f).unwrap();
            // What a file's own tests do to set a scene is not the engine asking the system.
            let code = text.split("#[cfg(test)]").next().unwrap();
            if name != "platform.rs" {
                for p in programs {
                    assert!(!code.contains(&format!("Command::new(\"{p}\")")), "{name} runs `{p}`: ask through `platform`");
                }
            }
            if !calls.contains(&name.as_str()) {
                assert!(!code.contains("libc::"), "{name} calls the system directly: ask through `platform`");
            }
        }
    }
}
