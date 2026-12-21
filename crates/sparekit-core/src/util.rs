use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `f` of every item, several at a time, in the order given. For work that waits on the disk
/// or on `git`.
pub(crate) fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(items.len());
    let mut all: Vec<(usize, R)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(x) = items.get(i) else { return mine };
                mine.push((i, f(x)));
            }
        };
        let hands: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        // A check that panicked must stop the scan, as it would on one thread.
        hands.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// RFC 3339 in UTC, without a date library.
pub fn iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Unix seconds from `YYYY-MM-DDTHH:MM:SS` followed by `Z` or nothing (UTC), ignoring
/// fractions. None for anything else.
pub fn parse_iso(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hh, mm, ss) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let rest = &s[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if !(rest.is_empty() || rest == "Z") || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = (if y2 >= 0 { y2 } else { y2 - 399 }) / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let t = days * 86_400 + hh * 3600 + mm * 60 + ss;
    u64::try_from(t).ok()
}

/// Every running process as (pid, full command line).
pub fn processes() -> Result<Vec<(i32, String)>, String> {
    Ok(crate::platform::processes()?.into_iter().map(|p| (p.pid, p.command)).collect())
}

/// What a command prints, or None when it can't run, fails, or takes longer than `limit`.
pub fn output_within(cmd: &mut std::process::Command, limit: std::time::Duration) -> Option<String> {
    let (status, out) = run_within(cmd, limit).ok()?;
    status.success().then_some(out)
}

/// How a command ended and what it printed. One that takes longer than `limit` is ended,
/// and that is an error: what it printed so far is only part of the answer.
pub fn run_within(cmd: &mut std::process::Command, limit: std::time::Duration) -> Result<(std::process::ExitStatus, String), String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().ok_or("no output")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = tx.send(out.read_to_end(&mut b).ok().map(|_| b));
    });
    let Ok(b) = rx.recv_timeout(limit) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("no answer in {} seconds", limit.as_secs()));
    };
    let status = child.wait().map_err(|e| e.to_string())?;
    let b = b.ok_or("its output couldn't be read")?;
    Ok((status, String::from_utf8_lossy(&b).into_owned()))
}

/// The program alone, out of `ps`'s `comm`. A process can name itself anything, and some put
/// their whole command line there, secrets included. So a path counts whole only when such
/// a file exists (paths hold spaces); otherwise only the first word does.
pub fn program_path(comm: &str) -> &str {
    let comm = comm.trim();
    if is_path(comm) && Path::new(comm).exists() {
        return comm;
    }
    comm.split_whitespace().next().unwrap_or("")
}

/// A whole path, not a name: from the root, on any system (`/…`, `C:\…`, `\\server\…`).
pub fn is_path(s: &str) -> bool {
    let b = s.as_bytes();
    s.starts_with('/') || s.starts_with(r"\\") || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

/// A program's name from its path, whichever separator the system writes, without the
/// `.exe` Windows ends programs with: `C:\…\claude.exe` and `/usr/bin/claude` are `claude`.
pub fn program_name(path: &str) -> &str {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match base.len().checked_sub(4) {
        Some(i) if base.is_char_boundary(i) && base[i..].eq_ignore_ascii_case(".exe") => &base[..i],
        _ => base,
    }
}

/// Newest modification time among `paths` that exist (unix seconds).
pub fn newest_mtime<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<u64> {
    paths
        .into_iter()
        .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .max()
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Free space available to the user on the volume holding `path`.
pub fn free_bytes(path: &Path) -> Option<u64> {
    disk_bytes(path).map(|(free, _)| free)
}

pub use crate::platform::{disk_bytes, pid_alive};

/// Memory, counted in 1024s as Activity Monitor does (a "24 GB" Mac has 24 × 1024³ bytes).
pub fn human_mem(n: u64) -> String {
    human((n as f64 / 1.073_741_824) as u64)
}

/// Decimal units, as Finder shows them.
pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 {
        format!("{:.1} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// `~/…` for display.
pub fn tilde(p: &Path) -> String {
    let home = crate::config::home();
    match p.strip_prefix(&home) {
        Ok(rest) if home != Path::new("/") => format!("~/{}", rest.display()),
        _ => p.display().to_string(),
    }
}

/// The one form a path is compared in: resolved, or as given when it can't be. Every path
/// that comes from outside (git, a process, an agent's record, the settings) passes through
/// here before it is compared with another.
pub fn canon(p: &Path) -> PathBuf {
    crate::platform::one_form(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()))
}

/// Is `p` the folder `dir`, or inside it? Asked of paths in one form (`canon`). Never
/// compare paths as text, or with `starts_with` directly: on some systems two spellings
/// name one folder, and a missed match makes a folder in use look free.
pub fn inside(p: &Path, dir: &Path) -> bool {
    crate::platform::inside(p, dir)
}

/// Does the path pass through these folders, one right after the other?
pub fn passes(p: &Path, names: &[&str]) -> bool {
    let parts: Vec<_> = p.components().map(|c| c.as_os_str()).collect();
    parts.windows(names.len()).any(|w| w.iter().zip(names).all(|(a, b)| *a == std::ffi::OsStr::new(b)))
}

/// This computer and this user, as a number that says nothing else about them. A scan is
/// tied to it: a state folder can be on a home shared by two machines, and a scan of one says
/// nothing true about the other. None when macOS won't say which computer this is.
pub fn machine() -> Option<String> {
    let id = crate::platform::computer()?;
    let uid = crate::platform::uid();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in b"sparekit".iter().chain(&id).chain(&uid.to_le_bytes()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Some(format!("{h:016x}"))
}

/// A short, stable id from the worktree's canonical path (FNV-1a, 12 hex digits). Two things
/// may still get the same one: `ScanReport::shared_id` and `Resource::same` are there for that.
pub fn id_for(p: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in p.as_os_str().as_encoded_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", h & 0xffff_ffff_ffff)
}

/// Open a link or a folder in whatever this system uses for it.
pub fn open(what: &str) {
    crate::platform::open(what)
}

/// Put a text where the person can paste it from. False when this system has no way.
pub fn copy(text: &str) -> bool {
    crate::platform::copy(text)
}

/// The newest change of anything under `p`, the folders themselves included. None when
/// something couldn't be read: then nothing is known. Links aren't followed.
pub fn newest_under(p: &Path) -> Option<u64> {
    let mut newest = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let m = std::fs::symlink_metadata(&d).ok()?;
        newest = newest.max(crate::platform::meta(&m).modified.unwrap_or(0));
        if !m.is_dir() {
            continue;
        }
        if let Some(all) = crate::list::in_full(&d, false) {
            for e in all {
                newest = newest.max(e.modified.unwrap_or(0));
                if e.is_dir {
                    stack.push(d.join(e.name));
                }
            }
            continue;
        }
        for e in std::fs::read_dir(&d).ok()? {
            let e = e.ok()?;
            if e.file_type().ok()?.is_dir() {
                stack.push(e.path());
            } else {
                let m = std::fs::symlink_metadata(e.path()).ok()?;
                newest = newest.max(crate::platform::meta(&m).modified.unwrap_or(0));
            }
        }
    }
    Some(newest)
}

#[cfg(test)]
mod tests {
    /// A program is known by its name whichever system wrote its path; Windows's agents are
    /// the same agents.
    #[test]
    fn a_program_is_named_the_same_on_every_system() {
        use super::{is_path, program_name};
        for (path, name) in [("/usr/local/bin/claude", "claude"), (r"C:\Users\me\.local\bin\claude.exe", "claude"), ("CLAUDE.EXE", "CLAUDE"), ("node", "node"), (r"\\srv\share\x.exe", "x"), ("a.exe.bak", "a.exe.bak")] {
            assert_eq!(program_name(path), name);
        }
        assert!(is_path("/bin/sh") && is_path(r"C:\Windows\cmd.exe") && is_path("c:/x") && is_path(r"\\srv\s"));
        assert!(!is_path("claude") && !is_path("C:") && !is_path("C:x"));
        assert_eq!(crate::holders::of_program(r"C:\Users\me\.local\bin\claude.exe").map(|h| h.id), Some("claude"));
        assert_eq!(crate::holders::of_script(r"C:\Users\me\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js").map(|h| h.id), crate::holders::of_script("/u/node_modules/@anthropic-ai/claude-code/cli.js").map(|h| h.id));
    }

    #[test]
    fn a_path_is_inside_a_folder_by_its_folders_not_its_letters() {
        use super::{inside, passes};
        use std::path::Path;
        let p = Path::new("/w/repo/.claude/worktrees/a");
        assert!(inside(p, Path::new("/w/repo")) && inside(p, p));
        assert!(!inside(Path::new("/w/repo-2"), Path::new("/w/repo")), "a longer name is another folder");
        assert!(passes(p, &[".claude", "worktrees"]));
        assert!(!passes(Path::new("/w/x.claude/worktrees/a"), &[".claude", "worktrees"]));
        assert!(!passes(Path::new("/w/.claude/x/worktrees"), &[".claude", "worktrees"]));
    }

    #[test]
    #[cfg(unix)]
    fn a_command_that_never_ends_is_given_up_on() {
        use std::process::Command;
        use std::time::{Duration, Instant};
        assert_eq!(super::output_within(Command::new("echo").arg("hi"), Duration::from_secs(10)).as_deref(), Some("hi\n"));
        assert_eq!(super::output_within(&mut Command::new("false"), Duration::from_secs(10)), None);
        let t = Instant::now();
        assert_eq!(super::output_within(Command::new("sleep").arg("60"), Duration::from_millis(200)), None);
        assert!(t.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn iso_known_dates() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_797_271_758), "2026-12-14T18:09:18Z");
        assert_eq!(super::iso(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn parse_iso_round_trips() {
        for t in [0u64, 951_782_400, 1_797_271_758] {
            assert_eq!(super::parse_iso(&super::iso(t)), Some(t));
        }
        assert_eq!(super::parse_iso("2026-12-14T18:09:18.123Z"), Some(1_797_271_758));
        assert_eq!(super::parse_iso("2026-12-14T18:09:18+02:00"), None);
        assert_eq!(super::parse_iso("yesterday"), None);
    }
}
