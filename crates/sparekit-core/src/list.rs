//! What is in a folder, with everything a scan asks about each file, in as few system calls
//! as the system allows. On a Mac one `getattrlistbulk` answers for many files at once, where
//! `readdir` and `lstat` take one call for each file, and one more for the bytes it shares.
//! A folder it can't answer for in full is read the slow way: the answers are the same.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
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
    #[cfg(target_os = "macos")]
    return bulk::list(dir, private);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (dir, private);
        None
    }
}

fn one_by_one(dir: &Path) -> Vec<Entry> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some(Entry {
                name: e.file_name(),
                is_dir: m.is_dir(),
                is_file: m.is_file(),
                mount: false,
                dev: m.dev(),
                ino: m.ino(),
                links: m.nlink(),
                bytes: m.blocks() * 512,
                modified: u64::try_from(m.mtime()).ok(),
                private: None,
            })
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod bulk {
    use super::Entry;
    use std::ffi::OsString;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStringExt;
    use std::path::Path;

    const ATTR_CMN_ERROR: u32 = 0x2000_0000;
    const MOUNT_POINT: u32 = 1; // DIR_MNTSTATUS_MNTPOINT
    const VREG: u32 = 1;
    const VDIR: u32 = 2;
    const COMMON: u32 = libc::ATTR_CMN_NAME | libc::ATTR_CMN_DEVID | libc::ATTR_CMN_OBJTYPE | libc::ATTR_CMN_MODTIME | libc::ATTR_CMN_FILEID;

    /// None when anything about the folder, or one entry in it, wasn't answered.
    pub fn list(dir: &Path, private: bool) -> Option<Vec<Entry>> {
        let fd = std::fs::File::open(dir).ok()?;
        let mut want = libc::attrlist {
            bitmapcount: libc::ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: COMMON | libc::ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_ERROR,
            volattr: 0,
            dirattr: libc::ATTR_DIR_MOUNTSTATUS | libc::ATTR_DIR_ALLOCSIZE,
            fileattr: libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE,
            forkattr: if private { libc::ATTR_CMNEXT_PRIVATESIZE } else { 0 },
        };
        let mut out = Vec::new();
        // u64s, so that the reply starts aligned.
        let mut buf = vec![0u64; 16 * 1024];
        let size = std::mem::size_of_val(buf.as_slice());
        loop {
            // SAFETY: `want` and `buf` outlive the call, and the kernel writes at most `size` bytes.
            let n = unsafe {
                libc::getattrlistbulk(
                    fd.as_raw_fd(),
                    (&raw mut want).cast(),
                    buf.as_mut_ptr().cast(),
                    size,
                    if private { u64::from(libc::FSOPT_ATTR_CMN_EXTENDED) } else { 0 },
                )
            };
            if n == 0 {
                return Some(out);
            }
            if n < 0 {
                return None;
            }
            // SAFETY: the same memory, as bytes.
            let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), size) };
            let mut at = 0;
            for _ in 0..n {
                let len = u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
                out.push(entry(bytes.get(at..at.checked_add(len)?)?)?);
                at += len;
            }
        }
    }

    struct Reader<'a>(&'a [u8], usize);

    impl Reader<'_> {
        fn u32(&mut self) -> Option<u32> {
            let v = self.0.get(self.1..self.1 + 4)?;
            self.1 += 4;
            Some(u32::from_ne_bytes(v.try_into().ok()?))
        }
        fn u64(&mut self) -> Option<u64> {
            let v = self.0.get(self.1..self.1 + 8)?;
            self.1 += 8;
            Some(u64::from_ne_bytes(v.try_into().ok()?))
        }
    }

    /// One reply: its length, which attributes it has, and those, each after the other in the
    /// order of their bits.
    fn entry(b: &[u8]) -> Option<Entry> {
        let mut r = Reader(b, 4);
        let (common, _, dir, file, fork) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        if common & ATTR_CMN_ERROR != 0 && r.u32()? != 0 || common & COMMON != COMMON {
            return None;
        }
        let name_at = r.1.checked_add_signed(r.u32()? as i32 as isize)?;
        let name_len = (r.u32()? as usize).checked_sub(1)?; // It ends with a NUL.
        let name = OsString::from_vec(b.get(name_at..name_at.checked_add(name_len)?)?.to_vec());
        let dev = r.u32()? as i32 as u64;
        let kind = r.u32()?;
        let modified = u64::try_from(r.u64()? as i64).ok();
        r.u64()?; // Nanoseconds.
        let ino = r.u64()?;
        let mount = dir & libc::ATTR_DIR_MOUNTSTATUS != 0 && r.u32()? & MOUNT_POINT != 0;
        let dir_bytes = if dir & libc::ATTR_DIR_ALLOCSIZE != 0 { r.u64()? } else { 0 };
        let links = if file & libc::ATTR_FILE_LINKCOUNT != 0 { r.u32()? as u64 } else { 1 };
        let file_bytes = if file & libc::ATTR_FILE_ALLOCSIZE != 0 { Some(r.u64()?) } else { None };
        let private = if fork & libc::ATTR_CMNEXT_PRIVATESIZE != 0 { u64::try_from(r.u64()? as i64).ok() } else { None };
        let is_dir = kind == VDIR;
        if !is_dir && (file_bytes.is_none() || file & libc::ATTR_FILE_LINKCOUNT == 0) {
            return None;
        }
        Some(Entry {
            name,
            is_dir,
            is_file: kind == VREG,
            mount,
            dev,
            ino,
            links,
            bytes: if is_dir { dir_bytes } else { file_bytes.unwrap_or(0) },
            modified,
            private,
        })
    }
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
        assert_eq!(key(bulk::list(dir, true).expect("answered")), key(one_by_one(dir)));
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
        let all = bulk::list(d, true).unwrap();
        let private = |n: &str| all.iter().find(|e| e.name == n).unwrap().private;
        assert_eq!(private("clone"), Some(0));
        assert!(list(&d.join("nothing"), true).is_empty());
    }
}
