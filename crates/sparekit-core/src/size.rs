//! Allocated size of a worktree, and what it's made of.

use crate::model::Part;
use std::collections::{HashMap, HashSet};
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
];

pub const OTHER: &str = "other files";
pub const OTHER_COMES_BACK: &str =
    "the committed files come back from the branch (git worktree add)";

pub fn is_build_dir(name: &str) -> bool {
    BUILD_DIRS.iter().any(|(n, _)| *n == name)
}

/// Allocated bytes under `root`, on its own volume, without following symlinks, split
/// by build folder. A hard-linked file counts once within the tree.
pub fn allocated(root: &Path) -> (u64, Vec<Part>) {
    let Ok(meta) = fs::symlink_metadata(root) else { return (0, vec![]) };
    let dev = meta.dev();
    let mut seen = HashSet::new();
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
    (total, parts)
}

/// Sizes of many trees, several at a time.
pub fn allocated_all(paths: &[PathBuf]) -> Vec<(u64, Vec<Part>)> {
    let out = Mutex::new(vec![(0u64, Vec::new()); paths.len()]);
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
                let r = allocated(&paths[i]);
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
