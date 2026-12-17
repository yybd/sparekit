//! Allocated size of a worktree, and what it's made of.

use crate::model::Part;
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Folders that tools regenerate, and how each one comes back after removal.
pub const BUILD_DIRS: &[(&str, &str)] = &[
    ("node_modules", "reinstalled by npm, pnpm or yarn install (a download)"),
    ("target", "rebuilt by cargo build (minutes, sometimes much longer)"),
    (".build", "rebuilt by swift build"),
    ("DerivedData", "rebuilt by the next Xcode build"),
    ("build", "rebuilt by the next build"),
    ("dist", "rebuilt by the next build"),
    ("out", "rebuilt by the next build"),
    (".next", "rebuilt by next build"),
    (".nuxt", "rebuilt by the next build"),
    (".svelte-kit", "rebuilt by the next build"),
    (".turbo", "refilled by the next Turborepo build"),
    (".parcel-cache", "refilled by the next Parcel build"),
    (".vite", "refilled by the next Vite run"),
    (".venv", "recreated by pip or uv install (a download)"),
    ("venv", "recreated by pip or uv install (a download)"),
    ("__pycache__", "recreated by Python on the next run"),
    (".pytest_cache", "recreated by the next pytest run"),
    (".mypy_cache", "recreated by the next mypy run"),
    ("Pods", "reinstalled by pod install (a download)"),
    (".gradle", "refilled by the next Gradle build"),
    (".cxx", "rebuilt by the next Android build"),
    (".expo", "refilled by Expo"),
    (".cache", "refilled by the tools that use it"),
    (".terraform", "downloaded again by terraform init"),
    (".dart_tool", "recreated by dart or flutter pub get"),
    (".angular", "refilled by the next Angular build"),
    (".nx", "refilled by the next Nx run"),
    (".tox", "recreated by the next tox run (a download)"),
    (".ruff_cache", "refilled by the next Ruff run"),
    (".zig-cache", "rebuilt by the next Zig build"),
];

pub const OTHER: &str = "other files";
pub const OTHER_COMES_BACK: &str =
    "the committed files come back from the branch (git worktree add)";

pub fn is_build_dir(name: &str) -> bool {
    BUILD_DIRS.iter().any(|(n, _)| *n == name)
}

/// What one walk over a tree found.
#[derive(Clone, Debug, Default)]
pub struct Measured {
    /// Allocated bytes. Blocks shared with files elsewhere are included.
    pub bytes: u64,
    /// The least that deleting the tree gives back; None when it wasn't asked for, or
    /// when the file system can't tell.
    pub frees: Option<u64>,
    pub parts: Vec<Part>,
}

/// A tree to measure, and whether to work out what deleting it frees (one more system
/// call per file).
pub struct Tree {
    pub path: PathBuf,
    pub frees: bool,
}

/// The bytes of one file that no other file shares: what deleting only this file gives
/// back. APFS clones share blocks until one of them changes.
#[cfg(target_os = "macos")]
fn private_bytes(p: &Path) -> Option<u64> {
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

#[cfg(not(target_os = "macos"))]
fn private_bytes(_: &Path) -> Option<u64> {
    None
}

/// Adds up what deleting a tree is sure to free. It is a lower bound: blocks that only
/// files inside the tree share would be freed too, but can't be told apart from blocks
/// shared with files elsewhere.
#[derive(Default)]
struct Frees {
    bytes: u64,
    answered: bool,
    refused: bool,
    /// inode → (links still not seen in this tree, its private bytes).
    links: HashMap<u64, (u64, u64)>,
}

impl Frees {
    fn add(&mut self, path: &Path, m: &fs::Metadata) {
        let blocks = m.blocks() * 512;
        if blocks == 0 || !m.is_file() {
            return;
        }
        if let Some((left, bytes)) = self.links.get_mut(&m.ino()) {
            *left = left.saturating_sub(1);
            // The last link: deleting the tree deletes the file itself.
            if *left == 0 {
                self.bytes += std::mem::take(bytes);
            }
            return;
        }
        let private = match private_bytes(path) {
            Some(n) => {
                self.answered = true;
                n.min(blocks)
            }
            None => {
                self.refused = true;
                0
            }
        };
        if m.nlink() > 1 {
            self.links.insert(m.ino(), (m.nlink() - 1, private));
        } else {
            self.bytes += private;
        }
    }

    /// One unreadable file adds nothing; when none answered, the size stays unknown.
    fn total(&self) -> Option<u64> {
        (self.answered || !self.refused).then_some(self.bytes)
    }
}

/// Measure what is under `root`, on its own volume, without following symlinks, split
/// by build folder. A hard-linked file counts once within the tree.
pub fn measure(root: &Path, want_frees: bool) -> Measured {
    let Ok(meta) = fs::symlink_metadata(root) else { return Measured::default() };
    let mut frees = want_frees.then(Frees::default);
    if let Some(f) = &mut frees {
        f.add(root, &meta);
    }
    let dev = meta.dev();
    let mut seen = std::collections::HashSet::new();
    let mut buckets: HashMap<&'static str, u64> = HashMap::new();
    let mut total = meta.blocks() * 512;
    *buckets.entry(OTHER).or_default() += total;
    let mut stack: Vec<(PathBuf, &'static str)> = vec![(root.to_path_buf(), OTHER)];
    while let Some((dir, bucket)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != dev {
                continue;
            }
            if let Some(f) = &mut frees {
                f.add(&e.path(), &m);
            }
            if !m.is_dir() && m.nlink() > 1 && !seen.insert(m.ino()) {
                continue;
            }
            let mut b = bucket;
            if m.is_dir() && bucket == OTHER {
                let name = e.file_name();
                if let Some((n, _)) = BUILD_DIRS.iter().find(|(n, _)| name == **n) {
                    b = n;
                }
            }
            let n = m.blocks() * 512;
            total += n;
            *buckets.entry(b).or_default() += n;
            if m.is_dir() {
                stack.push((e.path(), b));
            }
        }
    }
    let mut parts: Vec<Part> = buckets
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(name, bytes)| Part {
            name: name.to_string(),
            bytes,
            comes_back: BUILD_DIRS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, c)| c.to_string())
                .unwrap_or_else(|| OTHER_COMES_BACK.to_string()),
        })
        .collect();
    parts.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    Measured { bytes: total, frees: frees.and_then(|f| f.total()), parts }
}

/// Sizes of many trees, several at a time.
pub fn measure_all(paths: &[Tree]) -> Vec<Measured> {
    let out = Mutex::new(vec![Measured::default(); paths.len()]);
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= paths.len() {
                    break;
                }
                let r = measure(&paths[i].path, paths[i].frees);
                out.lock().unwrap()[i] = r;
            });
        }
    });
    out.into_inner().unwrap()
}

/// Allocated bytes of `paths` (files or folders) under `root`, without following symlinks.
/// None as soon as the total passes `limit`, or when one can't be read.
pub fn allocated_capped(root: &Path, paths: &[String], limit: u64) -> Option<u64> {
    let mut total = 0u64;
    let mut stack: Vec<PathBuf> = paths.iter().map(|p| root.join(p)).collect();
    while let Some(p) = stack.pop() {
        let m = fs::symlink_metadata(&p).ok()?;
        total += m.blocks() * 512;
        if total > limit {
            return None;
        }
        if m.is_dir() {
            for e in fs::read_dir(&p).ok()?.flatten() {
                stack.push(e.path());
            }
        }
    }
    Some(total)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    /// `n` bytes the file system can't squeeze or share by itself.
    fn write(p: &Path, n: u64) {
        fs::write(p, (0..n).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect::<Vec<_>>()).unwrap();
        fs::File::open(p).unwrap().sync_all().unwrap();
    }

    fn clone(a: &Path, b: &Path) {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
        // SAFETY: two valid paths in a temp folder.
        assert_eq!(unsafe { libc::clonefile(c(a).as_ptr(), c(b).as_ptr(), 0) }, 0);
    }

    fn trees() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        (t, a, b)
    }

    #[test]
    fn a_file_of_its_own_is_freed_whole() {
        let (_t, a, _) = trees();
        write(&a.join("x"), 2 * MB);
        let m = measure(&a, true);
        assert!(m.frees.unwrap() >= 2 * MB, "{m:?}");
        assert_eq!(measure(&a, false).frees, None);
    }

    #[test]
    fn a_clone_kept_elsewhere_frees_nothing() {
        let (_t, a, b) = trees();
        write(&a.join("x"), 2 * MB);
        clone(&a.join("x"), &b.join("x"));
        let m = measure(&a, true);
        assert!(m.bytes >= 2 * MB);
        assert!(m.frees.unwrap() < MB, "{m:?}");
    }

    #[test]
    fn a_hard_link_is_freed_only_with_its_last_name() {
        let (_t, a, b) = trees();
        write(&a.join("x"), 2 * MB);
        fs::hard_link(a.join("x"), a.join("y")).unwrap();
        assert!(measure(&a, true).frees.unwrap() >= 2 * MB, "both names are inside");
        fs::hard_link(a.join("x"), b.join("z")).unwrap();
        let m = measure(&a, true);
        assert!(m.bytes >= 2 * MB);
        assert_eq!(m.frees, Some(0), "the third name is outside");
    }
}
