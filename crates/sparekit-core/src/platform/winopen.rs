//! Who works inside a folder on Windows: the rules that turn what was read of each process
//! into the list of folders and files processes hold, or into "couldn't look". `windows`
//! reads; this decides nothing about Windows's calls, so its tests run on every system.
//!
//! Each process is read three ways: its working folder (from its own memory), its open
//! handles (from the system's list of handles), and its program and the modules it loaded.
//! The rules are Linux's (`procfs::open_files`): another user's process isn't ours to read;
//! one of ours, still running, that couldn't be read whole leaves every folder unknown, since
//! a file it holds could be anywhere (what wasn't looked at holds). Not one Windows
//! protects (a protected process, which only a program signed by Microsoft or an antivirus
//! maker can be, and which no other program can read: Defender's own, on every machine):
//! by the owner's word of 21.12.2026 it leaves the folders alone, as the system's own
//! programs do on Linux, and what of it can be read still is.

use super::Open;

/// Whose a process is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Mine,
    Others,
    /// Its user couldn't be read, and it runs in this user's session: it may be ours.
    Unknown,
}

/// What was read of one process. `Err` is a part that couldn't be read.
pub struct Seen {
    pub pid: i32,
    pub whose: Whose,
    pub name: String,
    /// Still there after a part of it couldn't be read: looked at again a moment later. One
    /// that ended has let go of its folder and files.
    pub running: bool,
    /// Windows protects it: only a signed system or antivirus program can be.
    pub protected: bool,
    pub cwd: Result<String, ()>,
    /// (how it holds it, path): `txt` its program, `mem` a module, a handle's number.
    pub files: Result<Vec<(String, String)>, ()>,
}

/// The processes' folders and files, each path in its one form. Err when the process list or
/// the handle list couldn't be read, when one of ours that runs couldn't be read whole, or
/// when no process's folder could be read. `only_cwd` asks for working folders alone: the
/// handles aren't needed then.
pub fn assemble(list: Result<Vec<Seen>, String>, handles: Result<(), String>, only_cwd: bool) -> Result<Vec<Open>, String> {
    let list = list?;
    if !only_cwd {
        handles.map_err(|e| format!("the open files couldn't be listed: {e}"))?;
    }
    let one = |p: &str| std::path::PathBuf::from(super::winpath::one_form(p));
    let in_part = |s: &Seen, what: &str| format!("one of your processes, {} (pid {}), couldn't be read whole ({what}): it may have a file open anywhere", s.name, s.pid);
    let (mut out, mut read) = (vec![], 0);
    for s in &list {
        if s.whose == Whose::Others {
            continue;
        }
        let held = s.running && !s.protected;
        match &s.cwd {
            Ok(c) => {
                read += 1;
                out.push(Open { pid: s.pid, command: s.name.clone(), cwd: one(c), fd: "cwd".into() });
            }
            Err(()) if held => return Err(in_part(s, "its working folder")),
            Err(()) if !s.running => continue,
            Err(()) => {}
        }
        if only_cwd {
            continue;
        }
        match &s.files {
            Ok(files) => out.extend(files.iter().map(|(fd, p)| Open { pid: s.pid, command: s.name.clone(), cwd: one(p), fd: fd.clone() })),
            Err(()) if held => return Err(in_part(s, "its open files")),
            Err(()) => {}
        }
    }
    if read == 0 {
        return Err("no process's working folder could be read".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(pid: i32, whose: Whose, cwd: Result<&str, ()>, files: Result<&[(&str, &str)], ()>) -> Seen {
        Seen {
            pid,
            whose,
            name: format!("p{pid}.exe"),
            running: true,
            protected: false,
            cwd: cwd.map(String::from),
            files: files.map(|f| f.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()),
        }
    }

    fn of(v: &[Open]) -> Vec<(i32, String, String)> {
        let mut v: Vec<_> = v.iter().map(|o| (o.pid, o.fd.clone(), o.cwd.to_string_lossy().into_owned())).collect();
        v.sort();
        v
    }

    /// A machine of three processes: a shell of ours in a repo, a node of ours with a file
    /// open and a native module loaded from `node_modules`, and another user's.
    fn machine() -> Vec<Seen> {
        vec![
            seen(10, Whose::Mine, Ok(r"C:\Users\me\repo\"), Ok(&[("txt", r"\\?\C:\Program Files\Git\bin\bash.exe")])),
            seen(20, Whose::Mine, Ok(r"C:\Users\me\repo"), Ok(&[("txt", r"C:\Program Files\nodejs\node.exe"), ("0x1a4", r"\\?\C:\Users\me\repo\log.txt"), ("mem", r"C:\Users\me\repo\node_modules\x\build\x.node")])),
            seen(30, Whose::Others, Err(()), Err(())),
        ]
    }

    #[test]
    fn each_way_of_reading_a_process_is_listed_in_one_form() {
        let all = assemble(Ok(machine()), Ok(()), false).unwrap();
        assert_eq!(
            of(&all),
            [
                (10, "cwd", r"C:\Users\me\repo"),
                (10, "txt", r"C:\Program Files\Git\bin\bash.exe"),
                (20, "0x1a4", r"C:\Users\me\repo\log.txt"),
                (20, "cwd", r"C:\Users\me\repo"),
                (20, "mem", r"C:\Users\me\repo\node_modules\x\build\x.node"),
                (20, "txt", r"C:\Program Files\nodejs\node.exe"),
            ]
            .map(|(p, f, c)| (p, f.to_string(), c.to_string()))
        );
        assert_eq!(of(&assemble(Ok(machine()), Ok(()), true).unwrap()).len(), 2, "working folders only");
    }

    /// Each way of finding who works in a folder, failing alone, leaves every folder unknown.
    #[test]
    fn each_way_failing_alone_is_couldnt_look() {
        // The process list.
        assert!(assemble(Err("no list".into()), Ok(()), true).is_err());
        // The handle list: open files are unknown, working folders are still read.
        assert!(assemble(Ok(machine()), Err("no handles".into()), false).unwrap_err().contains("no handles"));
        assert!(assemble(Ok(machine()), Err("no handles".into()), true).is_ok());
        // One process of ours: its working folder, then its handles and modules.
        let mut m = machine();
        m[1].cwd = Err(());
        assert!(assemble(Ok(m), Ok(()), true).unwrap_err().contains("pid 20"));
        let mut m = machine();
        m[1].files = Err(());
        assert!(assemble(Ok(m), Ok(()), false).unwrap_err().contains("pid 20"));
        let mut m = machine();
        m[1].files = Err(());
        assert!(assemble(Ok(m), Ok(()), true).is_ok(), "its files aren't asked for");
        // Nothing read at all.
        assert!(assemble(Ok(vec![seen(30, Whose::Others, Err(()), Err(()))]), Ok(()), true).is_err());
    }

    /// Whose it is: another user's is left alone; one whose user couldn't be read, in this
    /// user's session, counts as ours; one of ours that ended right after it couldn't be
    /// read holds nothing.
    #[test]
    fn whose_a_process_is_and_one_that_ended() {
        let mut m = machine();
        m.push(seen(40, Whose::Unknown, Err(()), Err(())));
        assert!(assemble(Ok(m), Ok(()), true).unwrap_err().contains("pid 40"));
        let mut m = machine();
        m.push(Seen { running: false, ..seen(40, Whose::Mine, Err(()), Err(())) });
        assert!(assemble(Ok(m), Ok(()), false).is_ok());
    }

    /// A process Windows protects (Defender's) can't be read by anyone: it leaves the
    /// folders alone, what of it was read still counts, and one that isn't protected still
    /// keeps every folder (the owner's word, 21.12.2026).
    #[test]
    fn a_protected_process_read_in_part_leaves_the_folders_alone() {
        let mut m = machine();
        m.push(Seen { protected: true, ..seen(50, Whose::Mine, Err(()), Ok(&[("0x10", r"C:\Users\me\repo\scan.lock")])) });
        let all = assemble(Ok(m), Ok(()), false).expect("a protected process leaves the folders alone");
        assert!(all.iter().any(|o| o.pid == 50 && o.cwd == std::path::Path::new(r"C:\Users\me\repo\scan.lock")), "what was read still is");
        let mut m = machine();
        m.push(Seen { protected: true, ..seen(50, Whose::Mine, Err(()), Err(())) });
        assert!(assemble(Ok(m), Ok(()), false).is_ok());
        let mut m = machine();
        m.push(seen(50, Whose::Mine, Err(()), Err(())));
        assert!(assemble(Ok(m), Ok(()), false).unwrap_err().contains("pid 50"), "not protected: as before");
    }
}
