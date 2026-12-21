//! macOS: what only it answers this way. Its programs (`ps`, `top`, `lsof`, `launchctl`, `plutil`,
//! `tmutil`, `sw_vers`, `osascript`, `open`), and its calls for the disk, this computer and
//! memory. What a folder holds, in bulk, is in `macos_files`.
//!
//! System: macOS, where all of sparekit runs. Past the last step of the order in
//!   docs/systems.md (6, stopping processes): `can_change` lets it act, `ONLY_KINDS` is empty.
//! Facts it gives: processes (`ps`), open files and sockets (`lsof`), services (`launchctl`),
//!   memory (the kernel, `top` for what is compressed), the disk, this computer, the
//!   system's version, property lists, Time Machine's local snapshots. Unknown when its
//!   program fails: `lsof` not finishing or not reading every process, `ps` giving nothing.
//!   A process's swap is never said apart. Programs keep their records under the home folder:
//!   `{app}` is `Library/Application Support`, `{caches}` `Library/Caches`, `{data}` `Library`;
//!   the temp folder is `/private/tmp`, sparekit's own files in its folder under `{app}`.
//! Methods it carries out: every one. It brings back what went to the Trash and a worktree;
//!   what `simctl` or `rustup` deleted and a stopped process don't come back.
//! Tested by: src/platform/macos.rs reading_what_ps_and_lsof_print, reading_what_top_prints,
//!   top_answers_for_every_user, reading_the_times_ps_prints;
//!   src/platform/mod.rs every_method_has_an_answer_on_every_system, the_system_is_asked_from_one_place;
//!   tests/cases.rs a_file_open_in_a_resource_keeps_it, what_cant_be_read_is_an_unknown_holding,
//!   a_method_the_system_cant_carry_out_is_review_and_shown, a_kind_with_no_source_here_is_not_shown;
//!   tests/providers.rs every_provider_runs_on_one_machine_and_every_resource_carries_its_evidence

use super::{Mem, Open, Process, Share, Socket};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Every process, one a line, with these `ps` columns. Err when `ps` can't run or fails.
fn ps(columns: &str) -> Result<String, String> {
    let out = Command::new("ps").args(["-axww", "-o", columns]).env("LC_ALL", "C").output().map_err(|e| format!("ps: {e}"))?;
    if !out.status.success() {
        return Err("ps failed".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every process. Err when `ps` can't run, fails or lists nothing.
pub fn processes() -> Result<Vec<Process>, String> {
    let names = ps("pid=,comm=")?;
    let names: HashMap<i32, &str> = names.lines().filter_map(|l| l.trim_start().split_once(' ')).filter_map(|(p, n)| Some((p.parse().ok()?, n.trim()))).collect();
    let all = ps("pid=,ppid=,uid=,stat=,pcpu=,time=,tty=,etime=,lstart=,command=")?;
    let mut v: Vec<Process> = all.lines().filter_map(|l| parse_ps(l, &names)).collect();
    // One that started between the two looks has no name yet: a third look, at those
    // alone, names it; one not there any more has ended.
    let unnamed: Vec<String> = v.iter().filter(|p| p.name.is_empty()).map(|p| p.pid.to_string()).collect();
    if !unnamed.is_empty() {
        let out = Command::new("ps").args(["-ww", "-o", "pid=,comm=", "-p", &unnamed.join(",")]).env("LC_ALL", "C").output().map_err(|e| format!("ps: {e}"))?;
        let again = String::from_utf8_lossy(&out.stdout).into_owned();
        let late: HashMap<i32, String> = again.lines().filter_map(|l| l.trim_start().split_once(' ')).filter_map(|(p, n)| Some((p.parse().ok()?, n.trim().to_string()))).collect();
        v.retain_mut(|p| {
            if !p.name.is_empty() {
                return true;
            }
            match late.get(&p.pid) {
                Some(n) => {
                    p.name = n.clone();
                    true
                }
                None => false,
            }
        });
    }
    if v.is_empty() {
        return Err("ps gave nothing".into());
    }
    Ok(v)
}

/// One line of `ps`, with the program's name from a second look: a name may hold spaces.
pub fn parse_ps(line: &str, names: &HashMap<i32, &str>) -> Option<Process> {
    let mut rest = line;
    let mut word = || {
        rest = rest.trim_start();
        let end = rest.find(' ').unwrap_or(rest.len());
        let (w, r) = rest.split_at(end);
        rest = r;
        w
    };
    let pid: i32 = word().parse().ok()?;
    let ppid = word().parse().ok()?;
    let uid = word().parse().ok()?;
    let ended = word().starts_with('Z');
    let cpu = word().parse().ok()?;
    let cpu_secs = cpu_time(word())?;
    let tty = !word().starts_with('?');
    let elapsed = etime(word())?;
    let start = (0..5).map(|_| word()).collect::<Vec<_>>().join(" ");
    let name = names.get(&pid).copied().unwrap_or("").to_string();
    Some(Process { pid, ppid, uid, ended, contained: false, start, elapsed, cpu, cpu_secs, tty, name, command: rest.trim().to_string() })
}

/// `ps`'s processor time: `m:ss.ss`, the minutes without a limit.
fn cpu_time(s: &str) -> Option<f64> {
    s.split(':').try_fold(0.0, |n, p| Some(n * 60.0 + p.parse::<f64>().ok()?))
}

/// `[[dd-]hh:]mm:ss` in seconds.
fn etime(s: &str) -> Option<u64> {
    let (days, hms) = s.split_once('-').unwrap_or(("0", s));
    let mut n = 0u64;
    for p in hms.split(':') {
        n = n * 60 + p.parse::<u64>().ok()?;
    }
    Some(days.parse::<u64>().ok()? * 86_400 + n)
}

/// `lsof` can hang on a network disk that went away.
const LSOF_LIMIT: Duration = Duration::from_secs(60);

/// The files processes have open, or only each one's working folder. Err when `lsof` can't
/// run or didn't finish: the caller must then treat every folder as possibly in use.
pub fn open_files(only_cwd: bool) -> Result<Vec<Open>, String> {
    let which: &[&str] = if only_cwd { &["-d", "cwd"] } else { &[] };
    let (status, text) = crate::util::run_within(Command::new("lsof").args(["-n", "-P", "-w"]).args(which).args(["-F", "pcfn"]), LSOF_LIMIT)
        .map_err(|e| format!("lsof: {e}"))?;
    // With no exit code it was ended in the middle, and what it printed is not the whole
    // list. It exits 1 when it couldn't read some process: a file that one holds open could
    // be in any folder, so the list says nothing of any. (Measured on 20.12.2026: on a Mac
    // with the user's and the system's processes running, it exits 0.)
    match status.code() {
        None => return Err("lsof was ended before it finished".into()),
        Some(0) => {}
        Some(n) => return Err(format!("lsof couldn't read every process (it exited {n})")),
    }
    if text.trim().is_empty() {
        return Err("lsof listed no processes".into());
    }
    Ok(parse_lsof(&text))
}

/// Only what has a path: sockets and pipes aren't anyone's folder.
pub fn parse_lsof(text: &str) -> Vec<Open> {
    let mut list = Vec::new();
    let (mut pid, mut command, mut fd) = (0i32, String::new(), String::new());
    for line in text.lines() {
        let (tag, rest) = line.split_at(line.len().min(1));
        match tag {
            "p" => {
                pid = rest.parse().unwrap_or(0);
                command.clear();
            }
            "c" => command = rest.to_string(),
            "f" => fd = rest.to_string(),
            // The system's own files are most of the list, and nothing there is ever offered.
            "n" if pid > 0 && rest.starts_with('/') && (fd == "cwd" || !["/System/", "/usr/lib/", "/dev/"].iter().any(|d| rest.starts_with(d))) => list.push(Open {
                pid,
                command: command.clone(),
                cwd: PathBuf::from(rest),
                fd: fd.clone(),
            }),
            _ => {}
        }
    }
    list
}

/// Who listens on the network, and who is connected.
pub fn sockets() -> Result<Vec<Socket>, String> {
    let v = parse_tcp(&text_of("lsof", &["-n", "-P", "-w", "-iTCP", "-F", "pnT"])?);
    // Something always listens on a Mac: nothing at all means lsof couldn't look.
    if v.is_empty() {
        return Err("lsof gave nothing".into());
    }
    Ok(v)
}

pub fn parse_tcp(out: &str) -> Vec<Socket> {
    let (mut pid, mut name, mut v) = (0, String::new(), vec![]);
    for l in out.lines() {
        if let Some(p) = l.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(n) = l.strip_prefix('n') {
            name = n.to_string();
        } else if let Some(st) = l.strip_prefix("TST=") {
            match st {
                "LISTEN" => v.push(Socket { pid, name: name.clone(), connected: false }),
                "ESTABLISHED" => v.push(Socket { pid, name: name.clone(), connected: true }),
                _ => {}
            }
        }
    }
    v
}

/// The processes the system itself keeps running, as services or apps: launchd's.
pub fn services() -> Result<HashSet<i32>, String> {
    let out = text_of("launchctl", &["list"])?;
    let v: HashSet<i32> = out.lines().filter_map(|l| l.split('\t').next()?.parse().ok()).collect();
    if v.is_empty() {
        return Err("launchctl gave nothing".into());
    }
    Ok(v)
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
///
/// The RAM is its resident size: it counts pages shared with other programs too, so the RAM
/// ending it gives back is at most this. The rest is what `top` says is compressed, in RAM or
/// gone on to the swap (macOS doesn't split it per process), at its size before compression.
/// Its footprint can't stand for either: it leaves out some of what is compressed (seen
/// 2026-12-20: a VM with a 2062 MB footprint and 2696 MB compressed). When `top` doesn't
/// answer, the footprint beyond the resident size is the rest.
pub fn memory(pid: i32) -> Mem {
    // SAFETY: the struct is plain numbers, and the call fills it or fails.
    let r = unsafe {
        let mut r: libc::rusage_info_v2 = std::mem::zeroed();
        let ok = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&mut r as *mut libc::rusage_info_v2).cast());
        if ok != 0 {
            return Mem::default();
        }
        r
    };
    let swapped = compressed_now().get(&pid).copied().unwrap_or(r.ri_phys_footprint.saturating_sub(r.ri_resident_size));
    Mem { ram: r.ri_resident_size, swapped }
}

/// How long `top` may take. It answers in well under a second.
const TOP_LIMIT: Duration = Duration::from_secs(5);

/// Every process's compressed memory, by pid, from one `top`, at its size before compression:
/// together they come to about what the compressor holds, not the RAM it takes. It reads
/// every user's processes, as `proc_pid_rusage` can't. None when it didn't answer.
fn top() -> Option<HashMap<i32, u64>> {
    let mut c = Command::new("top");
    c.args(["-l", "1", "-stats", "pid,cmprs"]).env("LC_ALL", "C");
    let out = crate::util::output_within(&mut c, TOP_LIMIT)?;
    let v = parse_top(&out);
    (!v.is_empty()).then_some(v)
}

/// The lines under `top`'s `PID CMPRS` heading.
fn parse_top(out: &str) -> HashMap<i32, u64> {
    out.lines()
        .skip_while(|l| !l.trim_start().starts_with("PID"))
        .skip(1)
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.parse().ok()?, top_bytes(w.next()?)?))
        })
        .collect()
}

/// `top`'s sizes: `0B`, `1088K`, `2062M`, `1.5G`, with a `+` or `-` after when it changed.
fn top_bytes(s: &str) -> Option<u64> {
    let s = s.trim_end_matches(['+', '-']);
    let unit = s.chars().last()?;
    let n: f64 = s[..s.len() - unit.len_utf8()].parse().ok()?;
    let k = match unit {
        'B' => 1.0,
        'K' => 1024.0,
        'M' => 1024.0 * 1024.0,
        'G' => 1024.0 * 1024.0 * 1024.0,
        'T' => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * k) as u64)
}

/// What is compressed of each process, from a `top` of the last few seconds: a scan asks for
/// many processes one by one, and one look answers them all.
fn compressed_now() -> std::sync::Arc<HashMap<i32, u64>> {
    use std::sync::{Arc, Mutex};
    type Look = (std::time::Instant, Arc<HashMap<i32, u64>>);
    static LAST: Mutex<Option<Look>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, m)) = last.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(10)) {
        return m.clone();
    }
    let m: Arc<HashMap<i32, u64>> = Arc::new(top().unwrap_or_default());
    *last = Some((std::time::Instant::now(), m.clone()));
    m
}

/// Every process's share of the memory, in one look: its resident size from `ps`, which
/// reads every user's, and what `top` says is compressed. None when `ps` didn't answer; no
/// compressed memory is said when `top` didn't.
pub fn memory_of_all() -> Option<Vec<Share>> {
    let compressed = top();
    let rss = ps("pid=,rss=").ok()?;
    let v: Vec<Share> = rss
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let pid: i32 = w.next()?.parse().ok()?;
            let kb: u64 = w.next()?.parse().ok()?;
            Some(Share { pid, ram: kb * 1024, compressed: compressed.as_ref().map(|c| c.get(&pid).copied().unwrap_or(0)), swap: None })
        })
        .collect();
    (!v.is_empty()).then_some(v)
}

/// Everything sparekit does is tried here: it removes, stops and brings back.
pub fn can_change() -> Result<(), String> {
    Ok(())
}

/// Every method is carried out here.
pub fn can(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash | SimctlDelete | SimctlRuntimeDelete | RustupUninstall | Terminate | SimctlShutdown | Worktree => super::Can::Yes,
    }
}

/// What a method did that this system brings back: what went to the Trash, and a worktree.
/// What a tool deleted, and a process that ended, don't come back by sparekit.
pub fn can_back(m: crate::model::Method) -> super::Can {
    use crate::model::Method::*;
    match m {
        None | Trash | Worktree => super::Can::Yes,
        SimctlDelete | SimctlRuntimeDelete | RustupUninstall | Terminate | SimctlShutdown => super::Can::No("not_back"),
    }
}

/// Where the system's own programs are, and those of installed apps: a process of one,
/// left with no parent, isn't something a developer forgot.
pub const SYSTEM_PROGRAMS: &[&str] = &["/Applications/", "/System/", "/usr/libexec/", "/Library/"];

/// Where apps are installed: an app standing in its own folder isn't working on a project.
pub const APP_FOLDERS: &[&str] = &["/Applications"];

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

/// The system's trash keeps no record beside what is moved into it.
pub fn trashed(_from: &Path, _to: &Path) {}
pub fn untrashed(_to: &Path) {}

/// What lists the files and folders processes have open: named where a scan says what it read.
pub const LISTS_OPEN: &str = "lsof";
/// This system's name, and what says which programs it keeps running.
pub const OS: &str = "macOS";
pub const LISTS_SERVICES: &str = "launchctl";

/// Empty: every kind is removed here.
pub const ONLY_KINDS: &[&str] = &[];

/// `alert` can show something here, when a person sits at the screen.
pub fn has_alert(_any_screen: bool) -> bool {
    true
}

/// A system alert with two buttons; true only when the person pressed `yes`. The words go
/// in as arguments, never as script.
pub fn alert(_any_screen: bool, title: &str, text: &str, no: &str, yes: &str) -> bool {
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

/// Open a link or a folder in whatever the system uses for it.
pub fn open(what: &str) {
    let _ = Command::new("/usr/bin/open").arg(what).status();
}

/// Put a text where the person can paste it from.
pub fn copy(text: &str) -> bool {
    use std::io::Write;
    // Otherwise a path that isn't ASCII comes out wrong.
    let child = Command::new("/usr/bin/pbcopy").env("LC_CTYPE", "UTF-8").stdin(std::process::Stdio::piped()).spawn();
    child.is_ok_and(|mut c| {
        let wrote = c.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
        c.wait().is_ok_and(|s| s.success()) && wrote
    })
}


// ---- The machine's memory, from the kernel.

use crate::memory::{split, vms, Memory, Pages};

/// The machine's memory now. None when the kernel couldn't be asked.
pub fn memory_now() -> Option<Memory> {
    let total: u64 = sysctl(c"hw.memsize")?;
    let mut m = split(total, page_size()?, &pages()?);
    let swap = sysctl::<libc::xsw_usage>(c"vm.swapusage");
    m.swap_used_bytes = swap.map_or(0, |s| s.xsu_used);
    m.swap_total_bytes = swap.map_or(0, |s| s.xsu_total);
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
            compressed_original: s.total_uncompressed_pages_in_compressor,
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

/// Where programs put what they need only while they run.
pub fn temp() -> PathBuf {
    PathBuf::from("/private/tmp")
}

/// A place under the home folder. `{app}` is where programs keep their data, `{caches}`
/// what they can make again, `{data}` what tools put beside those.
pub fn place(home: &Path, p: &str) -> PathBuf {
    let p = p.replacen("{app}", "Library/Application Support", 1).replacen("{caches}", "Library/Caches", 1).replacen("{data}", "Library", 1);
    home.join(p)
}

pub fn places(home: &Path) -> super::Places {
    super::Places {
        trash: Some(home.join(".Trash")),
        android_sdk: home.join("Library/Android/sdk"),
        xcode: Some(home.join("Library/Developer/Xcode")),
        ios_backups: Some(home.join("Library/Application Support/MobileSync/Backup")),
        simctl: Some(vec!["xcrun".into(), "simctl".into()]),
        vm_dirs: [
            ("docker-desktop", "Library/Containers/com.docker.docker/Data/vms"),
            ("orbstack", "Library/Group Containers/HUAQ24HBR6.dev.orbstack/data"),
            ("parallels", "Parallels"),
            ("utm", "Library/Containers/com.utmapp.UTM/Data/Documents"),
        ]
        .iter()
        .map(|(n, p)| (n.to_string(), home.join(p)))
        .collect(),
        cache_dirs: vec![
            ("Yarn", "{caches}/Yarn", "yarn cache clean"),
            ("CocoaPods", "{caches}/CocoaPods", "pod cache clean --all"),
            ("SwiftPM", "{caches}/org.swift.swiftpm", "swift package purge-cache"),
            ("Xcode Previews simulators", "{data}/Developer/Xcode/UserData/Previews", "xcrun simctl --set previews delete all"),
            ("Xcode test simulators", "{data}/Developer/XCTestDevices", "xcrun simctl --set testing delete all"),
        ],
        rustup: vec!["/opt/homebrew/bin/rustup".into(), "/usr/local/bin/rustup".into()],
        work_folders: vec!["Developer", "Projects", "code", "src"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_what_ps_and_lsof_print() {
        let names = HashMap::from([(7, "/a b/node")]);
        let l = "  7     1   501 Ss     0.4   0:01.50 ??       02-03:04:05 Sun Dec 13 10:00:00 2026     /a b/node x.js --y";
        let x = parse_ps(l, &names).unwrap();
        assert_eq!((x.ppid, x.uid, x.tty, x.ended), (1, 501, false, false));
        assert_eq!((x.elapsed, x.cpu_secs, x.start.as_str()), (2 * 86_400 + 11_045, 1.5, "Sun Dec 13 10:00:00 2026"));
        assert_eq!((x.name.as_str(), x.command.as_str()), ("/a b/node", "/a b/node x.js --y"));
        assert!(parse_ps(&l.replace("Ss", "Z "), &names).unwrap().ended);
        assert_eq!(parse_tcp("p7\nf3\nn*:80\nTST=LISTEN\nTQR=0\nf4\nna->b\nTST=ESTABLISHED\n").len(), 2);
    }

    #[test]
    fn reading_what_top_prints() {
        let out = "Processes: 3 total\nPhysMem: 21G used (2339M wired, 3398M compressor), 2116M unused.\n\n\
                   PID    CMPRS\n1158   431M \n86132  1088K\n7      1.5G+\n8      12M-\n9      N/A  \n";
        let m = parse_top(out);
        assert_eq!(m.get(&1158), Some(&(431 << 20)));
        assert_eq!(m.get(&86132), Some(&(1088 << 10)));
        assert_eq!((m.get(&7), m.get(&8)), (Some(&(3 << 29)), Some(&(12 << 20))));
        assert_eq!(m.len(), 4, "a size top couldn't read is left out: {m:?}");
    }

    #[test]
    fn top_answers_for_every_user() {
        let all = memory_of_all().unwrap();
        assert!(all.len() > 20);
        assert!(all.iter().any(|s| s.pid == std::process::id() as i32 && s.ram > 0));
    }

    #[test]
    fn reading_the_times_ps_prints() {
        assert_eq!(etime("26-01:02:03"), Some(26 * 86_400 + 3723));
        assert_eq!(etime("05:07"), Some(307));
        assert_eq!(cpu_time("1:01.50"), Some(61.5));
        assert_eq!(place(Path::new("/h"), "{caches}/pip"), Path::new("/h/Library/Caches/pip"));
        assert_eq!(place(Path::new("/h"), ".npm/_cacache"), Path::new("/h/.npm/_cacache"));
        assert_eq!(cpu_time("3:06.98"), Some(186.98));
        assert_eq!(cpu_time("1234:00.50"), Some(74040.5));
    }
}
