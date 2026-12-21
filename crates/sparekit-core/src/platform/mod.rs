//! Everything sparekit asks of the system it runs on, and nothing else: no file outside
//! this folder names a system, calls one, or runs one of its programs. Nothing here decides
//! anything.
//!
//! - `unix`: what macOS and Linux answer the same way.
//! - `macos`, `macos_files`: the rest, as macOS answers it. All of sparekit runs there.
//! - `linux`, `procfs`: the rest, as Linux answers it. `procfs` reads a given folder shaped
//!   like `/proc`, so its tests run on every system; `linux` points it at the real one.
//! - `windows`, `winpath`, `winopen`: everything, as Windows answers it. `winpath` works on a
//!   path's text, `winopen` on what was read of each process and `winbin` on the Recycle
//!   Bin's names and notes, so their tests run on every system.
//!
//! A system with no file here doesn't build, and that is the list of what it needs. A tool
//! that belongs to someone else (`git`, `xcrun simctl`, `rustup`) is not the system: it is
//! run by the code that knows it. A test below holds the line.
//!
//! The questions, each answered once per system:
//!
//! | Question | Answer |
//! |---|---|
//! | A file's numbers | `meta` |
//! | Everything in a folder, in one call | `list_in_full` (None: read one by one) |
//! | The bytes of a file no other file shares | `private_bytes` |
//! | Free and full size of a volume | `disk_bytes` |
//! | Every process; the files and folders they hold; who listens; what the system itself keeps running | `processes`, `open_files`, `sockets`, `services` |
//! | Is a process there; ask it to end; its memory | `pid_alive`, `ask_to_end`, `memory` |
//! | The machine's memory; every process's share of it, in one look | `memory_now`, `memory_of_all` |
//! | This user, this computer, this system's version | `uid`, `ADMIN`, `computer`, `os_version` |
//! | A link; a file only its owner reads; a path from bytes | `symlink`, `private`, `only_mine`, `path_of` |
//! | A path's one form; is a path inside a folder | `one_form`, `inside` |
//! | Where sparekit keeps its files | `state_dir` |
//! | Where this system keeps things: a path with `{app}`, `{caches}` or `{data}`; and the places only it has | `place`, `places`, `temp`, `in_trash`, `trash_note`, `trashed`, `untrashed` |
//! | Can this system carry out a method here, and bring back what it did | `can`, `can_back` |
//! | May sparekit remove, stop and bring back here, or only look | `can_change`, `OS`, `LISTS_OPEN`, `LISTS_SERVICES`, `ONLY_KINDS`, `SYSTEM_PROGRAMS`, `APP_FOLDERS` |
//! | Ask the person; show a folder, open a link, give a text to paste | `has_alert`, `alert`, `show`, `open`, `copy` |
//! | A value of a property list; local snapshots | `plist`, `local_snapshots` |

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_files;
#[cfg(target_os = "macos")]
pub use {macos::*, macos_files::*};

// Read from a root it is given, so it is tried on every system, Linux's own `/proc` only
// on Linux.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) mod procfs;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

// Worked on a path's text, so it is tried on every system, and used on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod winpath;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod winopen;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod winbin;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Whether this system can carry out a method, or bring back what one did. A method it
/// can't is said with the code of the words that say why, and what it would act on stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Can {
    Yes,
    No(&'static str),
}

/// The places only this system has, or has somewhere of its own. What every system keeps
/// under the same name in the home folder is written where it is used.
pub struct Places {
    /// None when the system has no trash.
    pub trash: Option<std::path::PathBuf>,
    pub android_sdk: std::path::PathBuf,
    pub xcode: Option<std::path::PathBuf>,
    pub ios_backups: Option<std::path::PathBuf>,
    /// How to run `simctl`; None where there are no simulators.
    pub simctl: Option<Vec<String>>,
    /// Virtual machines' disks: name, folder.
    pub vm_dirs: Vec<(String, std::path::PathBuf)>,
    /// Caches of tools only this system has: title, place, the tool's own way to clear it.
    pub cache_dirs: Vec<(&'static str, &'static str, &'static str)>,
    /// Where `rustup` may be, beyond the user's own.
    pub rustup: Vec<std::path::PathBuf>,
    /// Folders under the home folder where people keep their work, scanned when none is named.
    pub work_folders: Vec<&'static str>,
}

/// One running process, as the system tells it.
#[derive(Clone, Debug)]
pub struct Process {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    /// Already ended, and waiting for its parent to notice.
    pub ended: bool,
    /// It runs in a container: its files and its parents are another system's, and it is
    /// never a thing sparekit would stop.
    pub contained: bool,
    /// When it started, as the system writes it. With the pid it names one process for good.
    pub start: String,
    /// Seconds since it started.
    pub elapsed: u64,
    /// Share of a processor it uses now, in percent.
    pub cpu: f64,
    /// Processor time it has used since it started, in seconds.
    pub cpu_secs: f64,
    /// It has a terminal.
    pub tty: bool,
    /// The program, as the system names it: its path, or whatever the process calls itself.
    pub name: String,
    /// The whole command line. Never saved or shown.
    pub command: String,
}

/// One file a process has open. `cwd` is its path: the working folder itself when `fd` is
/// `cwd`, and the program it runs when `fd` is `txt`.
#[derive(Clone, Debug)]
pub struct Open {
    pub pid: i32,
    pub command: String,
    pub cwd: std::path::PathBuf,
    pub fd: String,
}

/// One TCP socket: `name` is "from->to" or "addr:port".
#[derive(Clone, Debug)]
pub struct Socket {
    pub pid: i32,
    pub name: String,
    pub connected: bool,
}

/// What the system keeps about a file.
pub struct Meta {
    /// The volume, and the file on it: together, which file this is.
    pub dev: u64,
    pub ino: u64,
    /// How many names it has.
    pub links: u64,
    /// Allocated bytes.
    pub bytes: u64,
    /// Seconds since 1970; None before it.
    pub modified: Option<u64>,
    pub read: Option<u64>,
    /// When its name, its place or what the system keeps about it last changed.
    pub changed: i64,
    pub owner: u32,
    /// Someone other than its owner may write it.
    pub others_write: bool,
}

/// A process's memory: what it holds in RAM now, and the rest of its footprint, which macOS
/// has compressed or put in swap. Ending it gives back the first as RAM; the second only
/// shrinks the compressor and the swap. Zero when the process can't be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mem {
    pub ram: u64,
    pub swapped: u64,
}

/// One process's share of the machine's memory, as the system tells it for every process at
/// once: what it holds in RAM, and the rest of its own memory, where the system says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Share {
    pub pid: i32,
    /// Its resident size: pages shared with other programs are counted in each.
    pub ram: u64,
    /// macOS: what of its memory is compressed, at its size before compression. macOS says it
    /// per process for what is still in RAM and what went on to the swap together, so this is
    /// both. None where it isn't told.
    pub compressed: Option<u64>,
    /// Linux: what of its memory is in swap. None where it isn't told apart.
    pub swap: Option<u64>,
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

#[cfg(test)]
mod tests {
    /// The system is asked from this folder only: its programs, its calls, and anything that
    /// differs between systems. A second system has one place to be written in, and the
    /// compiler lists what it hasn't answered.
    #[test]
    fn the_system_is_asked_from_one_place() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let programs = ["ps", "top", "lsof", "plutil", "tmutil", "sw_vers", "launchctl", "sqlite3", "osascript", "open", "/usr/bin/osascript", "/usr/bin/open"];
        let calls = ["libc::", "std::os::unix", "std::os::windows", "cfg(target_os", "cfg(unix", "cfg(windows", "cfg(not(target_os", "cfg!(target_os", "\"Library/", "\".Trash\"", "\"/private/"];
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
            let name = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&f).unwrap();
            // What a file's own tests do to set a scene is not the engine asking the system.
            let code = text.split("#[cfg(test)]").next().unwrap().split("#[cfg(all(test").next().unwrap();
            if name.starts_with("platform/") {
                continue;
            }
            for p in programs {
                assert!(!code.contains(&format!("Command::new(\"{p}\")")), "{name} runs `{p}`: ask through `platform`");
            }
            for c in calls {
                assert!(!code.contains(c), "{name} has `{c}`: what differs between systems goes in `platform`");
            }
        }
    }
}

#[cfg(test)]
mod can_tests {
    use super::{can, can_back, Can};
    use crate::model::Method;

    /// Every method has an answer on this system, of both questions (the compiler holds the
    /// rest: each system's `match` names every method). What every system has carries out
    /// here; a `No` is said with words a person reads.
    #[test]
    fn every_method_has_an_answer_on_every_system() {
        for m in Method::ALL {
            for answer in [can(m), can_back(m)] {
                if let Can::No(why) = answer {
                    assert!(["not_here", "not_back"].contains(&why), "{m:?}: {why}");
                }
            }
        }
        // Windows opens one method at a time (docs/plan.md, stage 9): `none` and `trash` so far.
        let open: &[Method] = if super::OS == "Windows" { &[Method::None, Method::Trash] } else { &[Method::None, Method::Trash, Method::RustupUninstall, Method::Terminate, Method::Worktree] };
        for &m in open {
            assert_eq!(can(m), Can::Yes, "{m:?}");
        }
        for m in [Method::Trash, Method::Worktree].into_iter().filter(|m| open.contains(m)) {
            assert_eq!(can_back(m), Can::Yes, "{m:?}");
        }
        for m in [Method::SimctlDelete, Method::SimctlRuntimeDelete, Method::RustupUninstall, Method::Terminate] {
            assert_eq!(can_back(m), Can::No("not_back"), "{m:?}");
        }
        if super::OS == "Windows" {
            assert!(super::can_change().is_err(), "only `scan` until the hand checks of 9.2 and 9.3");
        }
        assert!(crate::items::fact_en(&crate::model::Fact::new("not_here", &[])).contains("this system"));
    }
}

#[cfg(test)]
mod facts_tests {
    use super::*;

    /// The real system answers every fact it has: this test's own process is listed, alive,
    /// holds memory and is the user's; the machine, its memory and its disk are read; a file
    /// has an identity. What a system doesn't read yet says so (Windows's open files).
    #[test]
    fn this_system_answers_every_fact() {
        let me = std::process::id() as i32;
        let all = processes().unwrap();
        assert!(all.iter().any(|p| p.pid == me && p.uid == uid()), "this test, as this user");
        assert!(pid_alive(me) && !pid_alive(0));
        assert!(memory(me).ram > 0);
        assert!(memory_of_all().is_some_and(|v| v.iter().any(|s| s.pid == me && s.ram > 0)));
        assert!(memory_now().is_some_and(|m| m.total_bytes > 0 && m.free_bytes <= m.total_bytes));
        assert!(disk_bytes(&temp()).is_some_and(|(free, full)| full > 0 && free <= full));
        assert!(computer().is_some());
        assert!(os_version().is_some_and(|v| !v.is_empty()));
        let _ = (sockets(), services());
        let t = temp().join(format!("sparekit-facts-{me}"));
        std::fs::write(&t, vec![1u8; 10_000]).unwrap();
        assert!(!identity(&t).is_empty());
        let m = meta(&std::fs::metadata(&t).unwrap());
        assert!(m.bytes >= 10_000 && m.links >= 1 && m.modified.is_some());
        std::fs::remove_file(&t).unwrap();
        let cwd = crate::util::canon(&std::env::current_dir().unwrap());
        let mine = |open: &[Open], fd: &str| open.iter().any(|o| o.pid == me && o.fd == fd);
        let open = open_files(true).unwrap_or_else(|e| panic!("{LISTS_OPEN}: {e}"));
        assert!(mine(&open, "cwd"), "this test's own working folder");
        assert!(open.iter().any(|o| o.pid == me && crate::util::inside(&o.cwd, &cwd) && crate::util::inside(&cwd, &o.cwd)), "{cwd:?} in its one form");
        // Its program too, read with the open files.
        let all = open_files(false).unwrap_or_else(|e| panic!("{LISTS_OPEN}: {e}"));
        assert!(mine(&all, "cwd") && mine(&all, "txt"), "its folder and its program");
    }
}
