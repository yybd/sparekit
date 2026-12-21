//! Linux's answers that are files: `/proc`, and two under `/etc`. Each takes the folder to
//! read as `root`, so the tests run on a made-up one in a temp dir, on any system. Nothing
//! here runs a program: `lsof` and `ps` aren't always installed, and `ps` cuts a program's
//! name short.

use super::{Mem, Open, Process, Socket};
use crate::memory::Memory;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The pids under `root`. Err when it can't be read at all.
fn pids(root: &Path) -> Result<Vec<i32>, String> {
    let rd = fs::read_dir(root).map_err(|e| format!("{} can't be read: {e}", root.display()))?;
    let v: Vec<i32> = rd.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    if v.is_empty() {
        return Err(format!("{} lists no processes", root.display()));
    }
    Ok(v)
}

fn text(p: PathBuf) -> Option<String> {
    fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// A number after `key` on a line of its own, as `status` and `meminfo` write them.
fn field(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse().ok())
}

/// `stat`'s fields after the name. The name is in brackets and may hold anything, brackets
/// and spaces included, so the line is cut at the last one.
fn stat(root: &Path, pid: i32) -> Option<(String, Vec<String>)> {
    let s = text(root.join(pid.to_string()).join("stat"))?;
    let (open, close) = (s.find('(')?, s.rfind(')')?);
    Some((s[open + 1..close].to_string(), s[close + 1..].split_whitespace().map(str::to_string).collect()))
}

/// Each process's start and the processor time it has used, in ticks: one reading, to set
/// beside a later one.
pub fn ticks(root: &Path) -> HashMap<i32, (u64, u64)> {
    pids(root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|pid| {
            let (_, f) = stat(root, pid)?;
            let num = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
            Some((pid, (num(19)?, num(11)? + num(12)?)))
        })
        .collect()
}

/// A reading of `ticks`, and how many seconds ago it was made.
pub type Before<'a> = (&'a HashMap<i32, (u64, u64)>, f64);

/// Every process. `hz` is the kernel's clock ticks a second. `before` is an earlier reading
/// of `ticks` and how many seconds ago it was made: with it, `cpu` is how busy the process
/// is now. Err when `/proc` can't be read.
pub fn processes(root: &Path, hz: u64, before: Option<Before>) -> Result<Vec<Process>, String> {
    let hz = hz.max(1) as f64;
    let up: f64 = text(root.join("uptime")).and_then(|s| s.split_whitespace().next()?.parse().ok()).ok_or("how long the system is up can't be read")?;
    let boot = text(root.join("stat")).and_then(|s| field(&s, "btime")).ok_or("when the system started can't be read")?;
    let mut out = vec![];
    let mine = fs::read_link(root.join("self/ns/mnt")).ok();
    for pid in pids(root)? {
        // One that ended between the listing and now is simply not there.
        let Some((comm, f)) = stat(root, pid) else { continue };
        let num = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
        let (Some(ppid), Some(tty), Some(user), Some(sys), Some(started)) = (num(1), f.get(4).and_then(|v| v.parse::<i64>().ok()), num(11), num(12), num(19)) else { continue };
        let dir = root.join(pid.to_string());
        let Some(uid) = text(dir.join("status")).and_then(|s| field(&s, "Uid:")) else { continue };
        let cpu_secs = (user + sys) as f64 / hz;
        let elapsed = (up - started as f64 / hz).max(0.0);
        let args: Vec<String> = text(dir.join("cmdline")).map(|c| c.split('\0').filter(|a| !a.is_empty()).map(str::to_string).collect()).unwrap_or_default();
        // The program's own path. A process of another user, or the kernel's, gives only its name.
        let exe = fs::read_link(dir.join("exe")).ok().map(|p| PathBuf::from(p.to_string_lossy().trim_end_matches(" (deleted)")));
        // The kernel gives the file itself, with every link followed: a program installed as a
        // link (`bin/claude` to a folder of versions) loses its name. So the path it was started
        // by counts, when that is a whole path to this same file.
        let started_by = args.first().map(PathBuf::from).filter(|a| a.is_absolute() && exe.as_ref().is_some_and(|e| fs::canonicalize(a).is_ok_and(|real| real == *e)));
        let name = started_by.or(exe).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| comm.clone());
        let command = if args.is_empty() { comm.clone() } else { args.join(" ") };
        out.push(Process {
            pid,
            ppid: ppid as i32,
            uid: uid as u32,
            ended: f.first().is_some_and(|s| s == "Z"),
            // Its mounts are not this machine's. One that can't be asked is another user's,
            // which is never offered either.
            contained: matches!((&mine, fs::read_link(dir.join("ns/mnt"))), (Some(a), Ok(b)) if *a != b),
            // Ticks since the system started, and when it started: no other process ever has both.
            start: format!("{boot}+{started}"),
            elapsed: elapsed as u64,
            cpu: match before.and_then(|(was, secs)| Some((was.get(&pid).filter(|w| w.0 == started)?.1, secs)).filter(|(_, secs)| *secs > 0.0)) {
                // Since the earlier reading: what it is doing now.
                Some((was, secs)) => 100.0 * (user + sys).saturating_sub(was) as f64 / hz / secs,
                // One that started since, or no earlier reading: over its whole life.
                None if elapsed > 0.0 => 100.0 * cpu_secs / elapsed,
                None => 0.0,
            },
            cpu_secs,
            tty: tty != 0,
            name,
            command,
        });
    }
    if out.is_empty() {
        return Err(format!("{} lists no processes", root.display()));
    }
    Ok(out)
}

/// The system's own files are most of the list, and nothing there is ever offered.
const SYSTEM: &[&str] = &["/usr/lib/", "/usr/lib64/", "/lib/", "/lib64/", "/dev/", "/proc/", "/sys/", "/memfd:"];

/// The files processes have open, or only each one's working folder: `cwd` for that, `txt`
/// for the program, `mem` for a file mapped into memory, the number for the rest. A process
/// of another user can't be read and isn't in the list. Err when not one process could be:
/// the caller must then treat every folder as possibly in use.
/// Err also when a process of `uid`'s, still running, could be read only in part: its folder
/// and not its open files, or neither. A file it holds open could be in any folder, so
/// nothing can be said of any (what wasn't looked at holds). Not when that process is one of
/// the system's own (`system_own`): what of it can be read still is.
pub fn open_files(root: &Path, only_cwd: bool, uid: u32) -> Result<Vec<Open>, String> {
    let (mut out, mut read) = (vec![], 0);
    let mine = fs::read_link(root.join("self/ns/mnt")).ok();
    let mut ours: Option<Vec<Mount>> = None;
    // Asked after a read failed: one that has ended since, or is ending (a zombie keeps its
    // status and loses its files), holds nothing open.
    let running_own = |dir: &Path| {
        let pid = dir.file_name().and_then(|n| n.to_str()).and_then(|n| n.parse().ok()).unwrap_or(0);
        let running = stat(root, pid).is_some_and(|(_, f)| !matches!(f.first().map(String::as_str), Some("Z" | "X" | "x")));
        running && text(dir.join("status")).and_then(|s| field(&s, "Uid:")).is_some_and(|u| u == u64::from(uid))
    };
    // A process that is exiting has let go of its folder and files and still shows as
    // running for a moment, until it is a zombie: looked at again a little later, one
    // that ended holds nothing, and one still there and still unreadable holds as before.
    let own = |dir: &Path, unreadable: &dyn Fn() -> bool| {
        if !running_own(dir) {
            return false;
        }
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            if !running_own(dir) || !unreadable() {
                return false;
            }
        }
        true
    };
    let in_part = |pid: i32, _dir: &Path| {
        let command = stat(root, pid).map(|s| s.0).unwrap_or_default();
        format!("couldn't read all the open files of {command} (pid {pid})")
    };
    for pid in pids(root)? {
        let dir = root.join(pid.to_string());
        let cwd = match fs::read_link(dir.join("cwd")) {
            Ok(cwd) => {
                read += 1;
                Some(cwd)
            }
            // Another user's isn't ours to read; one of ours that ended between the two
            // reads has no files open.
            Err(_) if own(&dir, &|| fs::read_link(dir.join("cwd")).is_err()) => {
                if !system_own(root, pid) {
                    return Err(in_part(pid, &dir));
                }
                None
            }
            Err(_) => continue,
        };
        let command = stat(root, pid).map(|s| s.0).unwrap_or_default();
        // A process in a container names files as the container sees them. Where the file
        // is one of this machine's, mounted into it, its path here is what counts.
        let theirs = match (&mine, fs::read_link(dir.join("ns/mnt")).ok()) {
            (Some(a), Some(b)) if *a != b => Some(mounts(&dir.join("mountinfo"))),
            _ => None,
        };
        if theirs.is_some() && ours.is_none() {
            ours = Some(mounts(&root.join("self/mountinfo")));
        }
        let here = |path: PathBuf| match (&theirs, &ours) {
            (Some(t), Some(o)) => path.to_str().and_then(|p| host_path(t, o, p)).unwrap_or(path),
            _ => path,
        };
        let mut seen = HashSet::new();
        let mut add = |path: PathBuf, fd: &str| {
            let path = here(path);
            let s = path.to_string_lossy();
            // A file that was deleted while open is no one's folder any more.
            if !s.starts_with('/') || s.ends_with(" (deleted)") || (fd != "cwd" && SYSTEM.iter().any(|d| s.starts_with(d))) {
                return;
            }
            if seen.insert((path.clone(), fd == "cwd")) {
                out.push(Open { pid, command: command.clone(), cwd: path, fd: fd.to_string() });
            }
        };
        if let Some(cwd) = cwd {
            add(cwd, "cwd");
        }
        if only_cwd {
            continue;
        }
        if let Ok(exe) = fs::read_link(dir.join("exe")) {
            add(exe, "txt");
        }
        match fs::read_dir(dir.join("fd")) {
            Ok(fds) => {
                for e in fds.flatten() {
                    if let Ok(to) = fs::read_link(e.path()) {
                        add(to, &e.file_name().to_string_lossy());
                    }
                }
            }
            Err(_) if !system_own(root, pid) && own(&dir, &|| fs::read_dir(dir.join("fd")).is_err()) => return Err(in_part(pid, &dir)),
            Err(_) => {}
        }
        for l in text(dir.join("maps")).unwrap_or_default().lines() {
            // address perms offset dev inode path: the path is the rest, and may hold spaces.
            if let Some(at) = l.find('/') {
                add(PathBuf::from(&l[at..]), "mem");
            }
        }
    }
    if read == 0 {
        return Err(format!("no process's working folder could be read under {}", root.display()));
    }
    Ok(out)
}

/// Where the system's own programs are, that run under the user's id and that the system
/// keeps the user from reading whole: the user's service manager (`systemd --user`, which
/// holds a capability the user hasn't) and the like. Narrower than the platform's
/// `SYSTEM_PROGRAMS`: no app folder.
const SYSTEM_OWN: &[&str] = &["/usr/lib/systemd/", "/lib/systemd/", "/usr/libexec/", "/usr/sbin/", "/sbin/"];

/// A process that is one of the system's own: its program is in `SYSTEM_OWN`, or it is the
/// PAM helper `(sd-pam)` that the user's service manager starts. Its program is read from its
/// command line, all there is of a process that can't be read; a process can change its
/// own, so this is only asked of one the system already keeps from the user (the owner's
/// word, 21.12.2026: on every systemd desktop these two can't be read, and every folder
/// would be unknown).
fn system_own(root: &Path, pid: i32) -> bool {
    let argv0 = |pid: i32| text(root.join(pid.to_string()).join("cmdline")).and_then(|c| c.split('\0').next().map(str::to_string)).unwrap_or_default();
    let is_system = |p: &str| SYSTEM_OWN.iter().any(|d| p.starts_with(d));
    if is_system(&argv0(pid)) {
        return true;
    }
    let Some((name, f)) = stat(root, pid) else { return false };
    let parent = f.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    name == "(sd-pam)" && is_system(&argv0(parent))
}

/// One line of a `mountinfo`: a part of a file system (`root`, a path inside the one on
/// device `dev`) shown at `point`.
pub(crate) struct Mount {
    dev: String,
    root: String,
    point: String,
}

fn mounts(file: &Path) -> Vec<Mount> {
    // A space in a path is written `\040`, and so are a tab, a newline and a backslash.
    let plain = |s: &str| s.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\");
    text(file.to_path_buf())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut f = l.split(' ').skip(2);
            Some(Mount { dev: f.next()?.to_string(), root: plain(f.next()?), point: plain(f.next()?) })
        })
        .collect()
}

/// `path` cut of the folder `dir` it is in: "" for the folder itself, "/x" below it.
fn below<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(dir.trim_end_matches('/'))?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// Where a path of another mount namespace is on this machine: by the mount it is under
/// there, and a mount of the same device here that shows that part. None when it is in a
/// file system this machine doesn't show, such as the container's own.
fn host_path(theirs: &[Mount], ours: &[Mount], path: &str) -> Option<PathBuf> {
    // The mount it is under: the longest point, and of two on one point the later, which
    // covers the earlier.
    let (m, rest) = theirs.iter().rev().filter_map(|m| Some((m, below(path, &m.point)?))).max_by_key(|(m, _)| m.point.trim_end_matches('/').len())?;
    let inside = format!("{}{rest}", m.root.trim_end_matches('/'));
    let (o, rest) = ours.iter().rev().filter(|o| o.dev == m.dev).filter_map(|o| Some((o, below(&inside, &o.root)?))).max_by_key(|(o, _)| o.root.trim_end_matches('/').len())?;
    let at = format!("{}{rest}", o.point.trim_end_matches('/'));
    Some(PathBuf::from(if at.is_empty() { "/".to_string() } else { at }))
}

/// An address as `/proc/net/tcp` writes it: the bytes in hex, each four in the machine's
/// order, then the port.
fn address(s: &str) -> Option<(String, u16)> {
    let (hex, port) = s.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let mut bytes = vec![];
    for word in hex.as_bytes().chunks(8) {
        let n = u32::from_str_radix(std::str::from_utf8(word).ok()?, 16).ok()?;
        bytes.extend(n.to_ne_bytes());
    }
    let host = match bytes.len() {
        4 if bytes == [0; 4] => "*".to_string(),
        4 => std::net::Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string(),
        16 if bytes == [0; 16] => "*".to_string(),
        16 => format!("[{}]", std::net::Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?)),
        _ => return None,
    };
    Some((host, port))
}

/// Who listens on the network and who is connected, of the processes that can be read.
/// Err when the list of sockets can't be read.
pub fn sockets(root: &Path) -> Result<Vec<Socket>, String> {
    let mut owner: HashMap<String, i32> = HashMap::new();
    for pid in pids(root)? {
        for e in fs::read_dir(root.join(pid.to_string()).join("fd")).into_iter().flatten().flatten() {
            if let Some(inode) = fs::read_link(e.path()).ok().and_then(|to| Some(to.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.to_string())) {
                owner.entry(inode).or_insert(pid);
            }
        }
    }
    let v4 = text(root.join("net/tcp")).ok_or("the list of sockets can't be read")?;
    let v6 = text(root.join("net/tcp6")).unwrap_or_default();
    let mut out = vec![];
    for l in v4.lines().skip(1).chain(v6.lines().skip(1)) {
        let f: Vec<&str> = l.split_whitespace().collect();
        let (Some(local), Some(remote), Some(state), Some(inode)) = (f.get(1), f.get(2), f.get(3), f.get(9)) else { continue };
        let (Some(&pid), Some((host, port))) = (owner.get(*inode), address(local)) else { continue };
        match *state {
            "0A" => out.push(Socket { pid, name: format!("{host}:{port}"), connected: false }),
            "01" => {
                let Some((to, to_port)) = address(remote) else { continue };
                out.push(Socket { pid, name: format!("{host}:{port}->{to}:{to_port}"), connected: true });
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The processes systemd keeps running as services: those whose control group is a
/// service's. Err where there is no such group at all: then no one can say.
pub fn services(root: &Path) -> Result<HashSet<i32>, String> {
    let v: HashSet<i32> = pids(root)?
        .into_iter()
        .filter(|pid| text(root.join(pid.to_string()).join("cgroup")).is_some_and(|c| c.lines().any(|l| l.rsplit('/').next().is_some_and(|unit| unit.ends_with(".service")))))
        .collect();
    if v.is_empty() {
        return Err("no service of the system's was found".into());
    }
    Ok(v)
}

/// One process's memory. Zero when it can't be read.
pub fn memory(root: &Path, pid: i32) -> Mem {
    let dir = root.join(pid.to_string());
    let kb = |s: &str, ram: &str, swap: &str| Some(Mem { ram: field(s, ram)? * 1024, swapped: field(s, swap).unwrap_or(0) * 1024 });
    text(dir.join("smaps_rollup"))
        .and_then(|s| kb(&s, "Rss:", "Swap:"))
        .or_else(|| text(dir.join("status")).and_then(|s| kb(&s, "VmRSS:", "VmSwap:")))
        .unwrap_or_default()
}

/// Every process's share of the memory: its RAM and its swap. Kernel threads hold none of
/// their own, and a process that ended meanwhile is left out.
pub fn memory_of_all(root: &Path) -> Option<Vec<super::Share>> {
    let v: Vec<super::Share> = pids(root)
        .ok()?
        .into_iter()
        .map(|pid| (pid, memory(root, pid)))
        .filter(|(_, m)| m.ram + m.swapped > 0)
        .map(|(pid, m)| super::Share { pid, ram: m.ram, compressed: None, swap: Some(m.swapped) })
        .collect();
    (!v.is_empty()).then_some(v)
}

/// The machine's memory now. None when the kernel's count can't be read.
pub fn memory_now(root: &Path) -> Option<Memory> {
    let s = text(root.join("meminfo"))?;
    let kb = |k: &str| field(&s, k).map(|n| n * 1024);
    let total = kb("MemTotal:")?;
    let free = kb("MemFree:")?.min(total);
    // What the kernel gives up when asked: files it keeps in case they are read again, less
    // what is really memory shared between programs.
    let cached = (kb("Cached:").unwrap_or(0) + kb("Buffers:").unwrap_or(0) + kb("SReclaimable:").unwrap_or(0)).saturating_sub(kb("Shmem:").unwrap_or(0)).min(total - free);
    let used = total - free - cached;
    Some(Memory {
        total_bytes: total,
        used_bytes: used,
        compressed_bytes: kb("Zswap:").unwrap_or(0).min(used),
        compressed_original_bytes: kb("Zswapped:").unwrap_or(0),
        cached_bytes: cached,
        free_bytes: free,
        wired_bytes: (kb("Unevictable:").unwrap_or(0) + kb("SUnreclaim:").unwrap_or(0) + kb("KernelStack:").unwrap_or(0) + kb("PageTables:").unwrap_or(0)).min(used),
        swap_used_bytes: kb("SwapTotal:").unwrap_or(0).saturating_sub(kb("SwapFree:").unwrap_or(0)),
        swap_total_bytes: kb("SwapTotal:").unwrap_or(0),
        ..Default::default()
    })
}

/// The 16 bytes that are this computer, from `machine-id`: 32 hex digits.
pub fn computer(file: &Path) -> Option<[u8; 16]> {
    let s = text(file.to_path_buf())?;
    let s = s.trim();
    let mut id = [0u8; 16];
    if s.len() != 32 {
        return None;
    }
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    (id != [0u8; 16]).then_some(id)
}

/// The system's version, as `os-release` names it.
pub fn os_version(file: &Path) -> Option<String> {
    let s = text(file.to_path_buf())?;
    let value = |key: &str| s.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty() && v.len() < 20);
    // "debian 12": the number alone says little without whose it is.
    let v = value("VERSION_ID=")?;
    Some(value("ID=").map_or(v.clone(), |id| format!("{id} {v}")))
}

// A made-up `/proc` is built with Unix links and modes: tried on macOS and Linux.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_a_container_is_found_on_this_machine() {
        let m = |dev: &str, root: &str, point: &str| Mount { dev: dev.into(), root: root.into(), point: point.into() };
        let ours = [m("8:2", "/", "/"), m("8:17", "/", "/srv/data"), m("0:30", "/", "/proc")];
        let theirs = [m("0:99", "/", "/"), m("8:2", "/home/me/repo", "/app"), m("8:17", "/music", "/app/music"), m("8:2", "/etc/hosts", "/etc/hosts")];
        let at = |p: &str| host_path(&theirs, &ours, p).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(at("/app").as_deref(), Some("/home/me/repo"));
        assert_eq!(at("/app/node_modules/x").as_deref(), Some("/home/me/repo/node_modules/x"));
        assert_eq!(at("/app/music/a b").as_deref(), Some("/srv/data/music/a b"), "the mount nearest the file");
        assert_eq!(at("/etc/hosts").as_deref(), Some("/etc/hosts"));
        assert_eq!(at("/application"), None, "a name that only begins the same is the container's own");
        assert_eq!(at("/config"), None, "the container's own file system isn't on this machine");
        // A part of a disk this machine shows only from a folder down.
        let ours = [m("8:17", "/shared", "/mnt/shared")];
        let theirs = [m("8:17", "/shared/code", "/work"), m("8:17", "/private", "/p")];
        assert_eq!(host_path(&theirs, &ours, "/work/a").unwrap(), PathBuf::from("/mnt/shared/code/a"));
        assert_eq!(host_path(&theirs, &ours, "/p/a"), None);
    }
    use std::os::unix::fs::symlink;

    /// A made-up `/proc`: a shell, a dev server it started in a repo, and a process of
    /// another user, of which only the public files can be read.
    fn proc() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let w = |p: &str, s: &str| {
            fs::create_dir_all(r.join(p).parent().unwrap()).unwrap();
            fs::write(r.join(p), s).unwrap();
        };
        w("uptime", "1000.50 900.00\n");
        w("stat", "cpu  1 2 3\nbtime 1800000000\n");
        w("meminfo", "MemTotal:       8000 kB\nMemFree:        1000 kB\nBuffers:         100 kB\nCached:         2000 kB\nShmem:           300 kB\nSReclaimable:    200 kB\nUnevictable:      50 kB\nSwapTotal:      4000 kB\nSwapFree:       3000 kB\n");
        // pid (name) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime … starttime
        let stat = |pid: i32, name: &str, state: &str, ppid: i32, tty: i32, ticks: (u64, u64), start: u64| {
            format!("{pid} ({name}) {state} {ppid} {pid} {pid} {tty} -1 0 0 0 0 0 {} {} 0 0 20 0 1 0 {start} 1 1\n", ticks.0, ticks.1)
        };
        w("10/stat", &stat(10, "bash", "S", 1, 34816, (100, 50), 10_000));
        w("10/status", "Name:\tbash\nUid:\t1000\t1000\t1000\t1000\nVmRSS:\t    2048 kB\nVmSwap:\t     512 kB\n");
        w("10/cmdline", "-bash\0");
        w("10/cgroup", "0::/user.slice/user-1000.slice/session-3.scope\n");
        symlink("/usr/bin/bash", r.join("10/exe")).unwrap();
        symlink("/home/me", r.join("10/cwd")).unwrap();
        fs::create_dir(r.join("10/fd")).unwrap();

        // A name with a bracket and a space in it, and a program whose path has a space.
        w("20/stat", &stat(20, "node) x", "R", 10, 0, (3000, 1000), 50_000));
        w("20/status", "Name:\tnode\nUid:\t1000\t1000\t1000\t1000\n");
        w("20/smaps_rollup", "00400000-7ffe rw-p 00000000 00:00 0 [rollup]\nRss:              4096 kB\nPss:              3000 kB\nSwap:             1024 kB\n");
        w("20/cmdline", "/opt/my tools/node\0/home/me/repo/node_modules/.bin/vite\0--port\08080\0");
        w("20/cgroup", "0::/user.slice/user-1000.slice/user@1000.service/app.slice/vite.service\n");
        w("20/maps", "7f00-7f01 r-xp 00000000 08:01 11 /usr/lib/libc.so.6\n7f02-7f03 r--p 00000000 08:01 12 /home/me/repo/data file.db\n7f04-7f05 rw-p 00000000 00:00 0 \n");
        symlink("/opt/my tools/node", r.join("20/exe")).unwrap();
        symlink("/home/me/repo", r.join("20/cwd")).unwrap();
        fs::create_dir(r.join("20/fd")).unwrap();
        symlink("/home/me/repo/log.txt", r.join("20/fd/3")).unwrap();
        symlink("socket:[777]", r.join("20/fd/4")).unwrap();
        symlink("socket:[778]", r.join("20/fd/5")).unwrap();
        symlink("/home/me/repo/gone (deleted)", r.join("20/fd/6")).unwrap();
        symlink("/dev/null", r.join("20/fd/0")).unwrap();

        // A program installed as a link: the kernel names the file the link leads to.
        fs::create_dir_all(r.join("opt/versions")).unwrap();
        fs::write(r.join("opt/versions/2.1.0"), "").unwrap();
        symlink(r.join("opt/versions/2.1.0"), r.join("opt/claude")).unwrap();
        let real = fs::canonicalize(r.join("opt/versions/2.1.0")).unwrap();
        w("40/stat", &stat(40, "claude", "S", 10, 0, (1, 1), 60_000));
        w("40/status", "Name:\tclaude\nUid:\t1000\t1000\t1000\t1000\n");
        w("40/cmdline", &format!("{}\0--resume\0", r.join("opt/claude").display()));
        symlink(&real, r.join("40/exe")).unwrap();
        symlink("/home/me", r.join("40/cwd")).unwrap();
        fs::create_dir(r.join("40/fd")).unwrap();

        // Another user's: no exe, cwd or fd to read.
        w("30/stat", &stat(30, "sshd", "Z", 1, 0, (0, 0), 100));
        w("30/status", "Name:\tsshd\nUid:\t0\t0\t0\t0\n");
        w("30/cmdline", "");
        w("30/cgroup", "0::/system.slice/ssh.service\n");

        w("net/tcp", "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 777 1 x\n   1: 0100007F:1F90 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1000        0 778 1 x\n   2: 0100007F:0016 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 999 1 x\n");
        w("net/tcp6", "  sl  local_address                         remote_address                        st\n   0: 00000000000000000000000001000000:15B3 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 777 1 x\n");
        t
    }

    #[test]
    fn processes_are_read_whole_whatever_they_call_themselves() {
        let t = proc();
        let all = processes(t.path(), 100, None).unwrap();
        let p = |pid| all.iter().find(|p| p.pid == pid).unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(p(40).name, t.path().join("opt/claude").to_string_lossy(), "the name it was started by, not the version it leads to");
        let n = p(20);
        assert_eq!((n.ppid, n.uid, n.ended, n.tty), (10, 1000, false, false));
        assert_eq!(n.name, "/opt/my tools/node");
        assert_eq!(n.command, "/opt/my tools/node /home/me/repo/node_modules/.bin/vite --port 8080");
        assert_eq!((n.cpu_secs, n.elapsed, n.start.as_str()), (40.0, 500, "1800000000+50000"));
        assert_eq!(n.cpu, 100.0 * 40.0 / 500.5);
        // With a reading from two seconds ago, it is what the process did since: 100 ticks
        // of 100 a second. A process that sat idle all its life and works now is busy.
        assert_eq!(ticks(t.path())[&20], (50_000, 4000));
        let busy = |was: (u64, u64)| processes(t.path(), 100, Some((&HashMap::from([(20, was)]), 2.0))).unwrap().into_iter().find(|p| p.pid == 20).unwrap().cpu;
        assert_eq!(busy((50_000, 3900)), 50.0);
        assert_eq!(busy((50_000, 4000)), 0.0);
        assert_eq!(busy((49_000, 3900)), 100.0 * 40.0 / 500.5, "another process had this pid then");
        assert!(p(10).tty);
        // Another user's process is still counted, by the name the kernel gives it.
        assert_eq!((p(30).name.as_str(), p(30).command.as_str(), p(30).ended, p(30).uid), ("sshd", "sshd", true, 0));
        assert!(processes(&t.path().join("nothing"), 100, None).is_err());
    }

    #[test]
    fn open_files_name_the_folder_a_process_works_in() {
        let t = proc();
        let cwd = open_files(t.path(), true, 1000).unwrap();
        let of = |v: &[Open], pid| v.iter().filter(|o| o.pid == pid).map(|o| (o.fd.clone(), o.cwd.to_string_lossy().into_owned())).collect::<Vec<_>>();
        assert_eq!(cwd.len(), 3, "the process that can't be read isn't listed");
        assert_eq!(of(&cwd, 20), [("cwd".to_string(), "/home/me/repo".to_string())]);

        let mut all = of(&open_files(t.path(), false, 1000).unwrap(), 20);
        all.sort();
        // Not the system's library, not the socket, not the file that was deleted.
        assert_eq!(
            all,
            [("3", "/home/me/repo/log.txt"), ("cwd", "/home/me/repo"), ("mem", "/home/me/repo/data file.db"), ("txt", "/opt/my tools/node")].map(|(a, b)| (a.to_string(), b.to_string()))
        );
        // When nothing can be read, that is an error, not an empty list.
        fs::remove_file(t.path().join("10/cwd")).unwrap();
        fs::remove_file(t.path().join("20/cwd")).unwrap();
        fs::remove_file(t.path().join("40/cwd")).unwrap();
        assert!(open_files(t.path(), true, 1000).is_err());
    }

    /// A process of ours whose folder was read and whose open files weren't: no folder can be
    /// told free of it.
    #[test]
    fn a_process_read_in_part_keeps_every_folder() {
        use std::os::unix::fs::PermissionsExt;
        let t = proc();
        let fd = t.path().join("20/fd");
        fs::set_permissions(&fd, fs::Permissions::from_mode(0o000)).unwrap();
        let read = open_files(t.path(), false, 1000);
        fs::set_permissions(&fd, fs::Permissions::from_mode(0o755)).unwrap();
        let e = read.unwrap_err();
        assert!(e.contains("pid 20"), "{e}");
        // The same, with its folder unreadable too; another user's is still left alone.
        fs::remove_file(t.path().join("20/cwd")).unwrap();
        assert!(open_files(t.path(), true, 1000).unwrap_err().contains("pid 20"));
        assert!(open_files(t.path(), true, 4242).is_ok(), "another user's processes aren't ours to read");
    }

    /// The user's service manager and its PAM helper can't be read whole on a systemd
    /// desktop: they leave every folder as it was, what of them can be read is still read,
    /// and anything else of ours read in part still keeps every folder.
    #[test]
    fn the_systems_own_programs_read_in_part_leave_the_folders_alone() {
        use std::os::unix::fs::PermissionsExt;
        let t = proc();
        let r = t.path();
        let w = |p: &str, s: &str| {
            fs::create_dir_all(r.join(p).parent().unwrap()).unwrap();
            fs::write(r.join(p), s).unwrap();
        };
        let stat = |pid: i32, name: &str, ppid: i32| format!("{pid} ({name}) S {ppid} {pid} {pid} 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n");
        // systemd --user: no folder to read, its open files can be.
        w("60/stat", &stat(60, "systemd", 1));
        w("60/status", "Name:\tsystemd\nUid:\t1000\t1000\t1000\t1000\n");
        w("60/cmdline", "/usr/lib/systemd/systemd\0--user\0");
        fs::create_dir(r.join("60/fd")).unwrap();
        symlink("/home/me/.config/held.db", r.join("60/fd/7")).unwrap();
        // (sd-pam), started by it: neither can be read.
        w("61/stat", &stat(61, "(sd-pam)", 60));
        w("61/status", "Name:\t(sd-pam)\nUid:\t1000\t1000\t1000\t1000\n");
        w("61/cmdline", "(sd-pam)\0");
        fs::create_dir(r.join("61/fd")).unwrap();
        fs::set_permissions(r.join("61/fd"), fs::Permissions::from_mode(0o000)).unwrap();
        let read = open_files(r, false, 1000);
        fs::set_permissions(r.join("61/fd"), fs::Permissions::from_mode(0o755)).unwrap();
        let read = read.expect("the system's own leave the folders alone");
        assert!(read.iter().any(|o| o.pid == 60 && o.cwd == Path::new("/home/me/.config/held.db")), "what can be read still is");
        assert!(!read.iter().any(|o| o.pid == 60 && o.fd == "cwd"));
        // A `(sd-pam)` started by anything else is no system's, nor a setuid program of ours.
        w("61/stat", &stat(61, "(sd-pam)", 10));
        fs::remove_dir(r.join("61/fd")).unwrap();
        assert!(open_files(r, true, 1000).unwrap_err().contains("pid 61"));
        fs::remove_dir_all(r.join("61")).unwrap();
        w("62/stat", &stat(62, "sudo", 10));
        w("62/status", "Name:\tsudo\nUid:\t1000\t0\t0\t0\n");
        w("62/cmdline", "sudo\0-n\0/tmp/job\0");
        assert!(open_files(r, true, 1000).unwrap_err().contains("pid 62"));
    }

    /// A process that is exiting has let go of its folder before it shows as ended: when it
    /// ends a moment after the failed read, it holds nothing; one still there still holds.
    #[test]
    fn a_process_that_ends_right_after_a_failed_read_holds_nothing() {
        let t = proc();
        let r = t.path().to_path_buf();
        fs::create_dir_all(r.join("70")).unwrap();
        fs::write(r.join("70/stat"), "70 (git) R 10 70 70 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n").unwrap();
        fs::write(r.join("70/status"), "Name:\tgit\nUid:\t1000\t1000\t1000\t1000\n").unwrap();
        let ending = r.clone();
        let end = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            fs::write(ending.join("70/stat"), "70 (git) Z 10 70 70 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n").unwrap();
        });
        assert!(open_files(&r, true, 1000).is_ok(), "it ended: nothing of it to hold");
        end.join().unwrap();
        fs::write(r.join("70/stat"), "70 (git) R 10 70 70 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n").unwrap();
        assert!(open_files(&r, true, 1000).unwrap_err().contains("pid 70"), "still there, still unreadable");
    }

    #[test]
    fn a_process_read_in_part_keeps_every_folder_and_offers_again_when_it_reads() {
        let t = proc();
        assert!(open_files(t.path(), false, 1000).is_ok());
        // One of ours that is ending has lost its files: it holds none open.
        let r = t.path();
        fs::create_dir_all(r.join("50")).unwrap();
        fs::write(r.join("50/stat"), "50 (cargo) Z 10 50 50 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n").unwrap();
        fs::write(r.join("50/status"), "Name:\tcargo\nUid:\t1000\t1000\t1000\t1000\n").unwrap();
        assert!(open_files(r, false, 1000).is_ok());
    }

    #[test]
    fn sockets_services_and_memory() {
        let t = proc();
        let mut s: Vec<(i32, String, bool)> = sockets(t.path()).unwrap().into_iter().map(|s| (s.pid, s.name, s.connected)).collect();
        s.sort();
        // The socket whose process can't be read has no one to belong to.
        assert_eq!(s, [(20, "*:8080".to_string(), false), (20, "127.0.0.1:8080->127.0.0.1:54321".to_string(), true), (20, "[::1]:5555".to_string(), false)]);
        // A unit of the user's own systemd is a service too; a login session is not.
        assert_eq!(services(t.path()).unwrap(), HashSet::from([20, 30]));
        assert_eq!(memory(t.path(), 20), Mem { ram: 4096 * 1024, swapped: 1024 * 1024 });
        assert_eq!(memory(t.path(), 10), Mem { ram: 2048 * 1024, swapped: 512 * 1024 }, "from status, when the rollup can't be read");
        assert_eq!(memory(t.path(), 30), Mem::default());
        let mut all: Vec<(i32, u64, Option<u64>)> = memory_of_all(t.path()).unwrap().into_iter().map(|s| (s.pid, s.ram, s.swap)).collect();
        all.sort();
        assert_eq!(all, [(10, 2048 * 1024, Some(512 * 1024)), (20, 4096 * 1024, Some(1024 * 1024))], "one that holds nothing is left out");
        let m = memory_now(t.path()).unwrap();
        assert_eq!((m.total_bytes, m.free_bytes, m.cached_bytes, m.used_bytes), (8000 * 1024, 1000 * 1024, 2000 * 1024, 5000 * 1024));
        assert_eq!((m.swap_used_bytes, m.wired_bytes), (1000 * 1024, 50 * 1024));
        assert_eq!(m.used_bytes + m.cached_bytes + m.free_bytes, m.total_bytes);
    }

    #[test]
    fn this_computer_and_its_version() {
        let t = tempfile::tempdir().unwrap();
        let (id, os) = (t.path().join("machine-id"), t.path().join("os-release"));
        fs::write(&id, "000102030405060708090a0b0c0d0e0f\n").unwrap();
        assert_eq!(computer(&id).unwrap()[..4], [0, 1, 2, 3]);
        fs::write(&id, "short\n").unwrap();
        assert_eq!(computer(&id), None);
        fs::write(&os, "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\n").unwrap();
        assert_eq!(os_version(&os).as_deref(), Some("24.04"));
        fs::write(&os, "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\nVERSION_ID=\"24.04\"\n").unwrap();
        assert_eq!(os_version(&os).as_deref(), Some("ubuntu 24.04"));
    }
}
