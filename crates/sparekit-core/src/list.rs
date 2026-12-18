//! What is in a folder, with everything a scan asks about each file, in as few system calls
//! as the system allows: `platform::list_in_full` answers for many files at once where the
//! system can. A folder it can't answer for in full is read the slow way, one file at a
//! time: the answers are the same.

use std::ffi::OsString;
use std::fs;
use std::path::Path;

pub struct Entry {
    pub name: OsString,
    pub is_dir: bool,
    pub is_file: bool,
    /// Another volume is mounted here.
    pub mount: bool,
    pub dev: u64,
    pub ino: u64,
    pub links: u64,
    /// Allocated bytes.
    pub bytes: u64,
    /// Seconds since 1970 of the last change; None before it.
    pub modified: Option<u64>,
    /// The bytes no other file shares, when they were asked for and the system knows.
    pub private: Option<u64>,
}

/// Links aren't followed. Empty when the folder can't be read.
pub fn list(dir: &Path, private: bool) -> Vec<Entry> {
    in_full(dir, private).unwrap_or_else(|| one_by_one(dir))
}

/// None unless every entry was answered for. For a check that must not miss one: it then
/// looks by itself, and says so when it can't.
pub fn in_full(dir: &Path, private: bool) -> Option<Vec<Entry>> {
    crate::platform::list_in_full(dir, private)
}

fn one_by_one(dir: &Path) -> Vec<Entry> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let at = crate::platform::meta(&m);
            Some(Entry {
                name: e.file_name(),
                is_dir: m.is_dir(),
                is_file: m.is_file(),
                mount: false,
                dev: at.dev,
                ino: at.ino,
                links: at.links,
                bytes: at.bytes,
                modified: at.modified,
                private: None,
            })
        })
        .collect()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// The fast way must say exactly what `lstat` says. Everything the scan decides by the
    /// size or the age of a file rests on it.
    fn same(dir: &Path) {
        let key = |v: Vec<Entry>| -> BTreeMap<OsString, _> {
            v.into_iter().map(|e| (e.name, (e.is_dir, e.is_file, e.dev, e.ino, if e.is_dir { 0 } else { e.links }, e.bytes, e.modified))).collect()
        };
        assert_eq!(key(crate::platform::list_in_full(dir, true).expect("answered")), key(one_by_one(dir)));
    }

    #[test]
    fn both_ways_say_the_same() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        for i in 0..3000 {
            fs::write(d.join(format!("file with a longer name ‏שם {i}")), "x".repeat(i)).unwrap();
        }
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(d.join("sub/big"), vec![7u8; 300_000]).unwrap();
        fs::hard_link(d.join("sub/big"), d.join("second name")).unwrap();
        std::os::unix::fs::symlink("sub", d.join("link")).unwrap();
        let old = std::process::Command::new("touch").args(["-t", "196001010000"]).arg(d.join("sub/old")).status();
        assert!(old.unwrap().success());
        assert!(std::process::Command::new("cp").arg("-c").arg(d.join("sub/big")).arg(d.join("clone")).status().unwrap().success());
        same(d);
        same(&d.join("sub"));
        let all = crate::platform::list_in_full(d, true).unwrap();
        let private = |n: &str| all.iter().find(|e| e.name == n).unwrap().private;
        assert_eq!(private("clone"), Some(0));
        assert!(list(&d.join("nothing"), true).is_empty());
    }
}
