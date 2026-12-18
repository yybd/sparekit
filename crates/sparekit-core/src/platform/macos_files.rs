//! macOS: what a folder holds, asked in bulk, and the bytes of a file no other file shares.
//! One `getattrlistbulk` answers for many files at once, where `readdir` and `lstat` take a
//! call for each; APFS knows which blocks a clone shares.

use crate::list::Entry;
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
pub fn list_in_full(dir: &Path, private: bool) -> Option<Vec<Entry>> {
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

/// The bytes of one file that no other file shares: what deleting only this file gives
/// back. APFS clones share blocks until one of them changes.
pub fn private_bytes(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    #[repr(C, packed(4))]
    struct Reply {
        len: u32,
        bytes: i64,
    }
    let path = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut want = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: libc::ATTR_CMNEXT_PRIVATESIZE,
    };
    let mut got = Reply { len: 0, bytes: 0 };
    let size = std::mem::size_of::<Reply>();
    // SAFETY: both structs outlive the call, and the kernel writes at most `size` bytes.
    let r = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut want).cast(),
            (&raw mut got).cast(),
            size,
            libc::FSOPT_NOFOLLOW | libc::FSOPT_ATTR_CMN_EXTENDED,
        )
    };
    let (len, bytes) = (got.len, got.bytes);
    if r != 0 || len as usize != size { None } else { u64::try_from(bytes).ok() }
}
