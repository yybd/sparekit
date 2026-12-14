//! Allocated size of a folder tree.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Allocated bytes under `root`, on its own volume, without following symlinks.
/// A hard-linked file counts once within the tree.
pub fn allocated(root: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(root) else { return 0 };
    let dev = meta.dev();
    let mut seen = HashSet::new();
    let mut total = meta.blocks() * 512;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != dev {
                continue;
            }
            if !m.is_dir() && m.nlink() > 1 && !seen.insert(m.ino()) {
                continue;
            }
            total += m.blocks() * 512;
            if m.is_dir() {
                stack.push(e.path());
            }
        }
    }
    total
}

/// Sizes of many trees, several at a time.
pub fn allocated_all(paths: &[PathBuf]) -> Vec<u64> {
    let out = Mutex::new(vec![0u64; paths.len()]);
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
                let n = allocated(&paths[i]);
                out.lock().unwrap()[i] = n;
            });
        }
    });
    out.into_inner().unwrap()
}
