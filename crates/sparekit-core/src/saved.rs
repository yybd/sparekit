//! Copies of a worktree's git-ignored files that aren't build output, kept in the state
//! folder before the worktree is removed, so `restore` can put them back.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

/// Copy `paths` (relative to `root`) into a new folder under `<state>/saved/`.
/// On any error the partial copy is deleted and nothing is kept.
pub fn save(state_dir: &Path, id: &str, stamp: u64, root: &Path, paths: &[String]) -> Result<PathBuf, String> {
    let dst = state_dir.join("saved").join(format!("{id}-{stamp}"));
    if dst.exists() {
        return Err(format!("{} already exists", dst.display()));
    }
    let r = (|| {
        fs::create_dir_all(&dst).map_err(|e| format!("can't create {}: {e}", dst.display()))?;
        for p in paths {
            if p.split('/').any(|c| c == ".." || c.is_empty()) {
                return Err(format!("odd path from git: {p}"));
            }
            let to = dst.join(p);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("can't create {}: {e}", parent.display()))?;
            }
            copy_tree(&root.join(p), &to, false)?;
        }
        Ok(())
    })();
    match r {
        Ok(()) => Ok(dst),
        Err(e) => {
            let _ = fs::remove_dir_all(&dst);
            Err(e)
        }
    }
}

/// Every file and link of the copy is in `root` as it was copied: same kind, same bytes.
/// What can't be read counts as gone. A failed removal may drop the copy only on this.
pub fn all_still_there(saved: &Path, root: &Path) -> bool {
    let Ok(rd) = fs::read_dir(saved) else { return false };
    for e in rd {
        let Ok(e) = e else { return false };
        let (ours, theirs) = (e.path(), root.join(e.file_name()));
        let (Ok(a), Ok(b)) = (fs::symlink_metadata(&ours), fs::symlink_metadata(&theirs)) else { return false };
        let same = if a.is_dir() {
            b.is_dir() && all_still_there(&ours, &theirs)
        } else if a.file_type().is_symlink() {
            b.file_type().is_symlink() && fs::read_link(&ours).ok() == fs::read_link(&theirs).ok()
        } else {
            b.is_file() && a.len() == b.len() && matches!((fs::read(&ours), fs::read(&theirs)), (Ok(x), Ok(y)) if x == y)
        };
        if !same {
            return false;
        }
    }
    true
}

/// How many files and links a saved folder holds. What can't be read counts as missing.
pub fn count_files(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match fs::symlink_metadata(e.path()) {
            Ok(m) if m.is_dir() => count_files(&e.path()),
            Ok(_) => 1,
            Err(_) => 0,
        })
        .sum()
}

/// Copy a saved folder's contents back into `root`, never over a file that is there.
/// Returns how many were put back and how many were skipped because something was there.
pub fn put_back(saved: &Path, root: &Path) -> Result<(usize, usize), String> {
    let mut put = 0;
    let mut skipped = 0;
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let from = saved.join(&rel);
        let rd = fs::read_dir(&from).map_err(|e| format!("can't read {}: {e}", from.display()))?;
        for e in rd {
            let e = e.map_err(|e| format!("can't read {}: {e}", from.display()))?;
            let rel = rel.join(e.file_name());
            let to = root.join(&rel);
            let m = fs::symlink_metadata(e.path()).map_err(|e| e.to_string())?;
            if m.is_dir() && to.is_dir() {
                stack.push(rel);
            } else if fs::symlink_metadata(&to).is_ok() {
                skipped += 1;
            } else {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent).map_err(|e| format!("can't create {}: {e}", parent.display()))?;
                }
                copy_tree(&e.path(), &to, true)?;
                put += 1;
            }
        }
    }
    Ok((put, skipped))
}

/// Files, folders and symlinks (copied as links, never followed).
fn copy_tree(from: &Path, to: &Path, keep_existing: bool) -> Result<(), String> {
    let m = fs::symlink_metadata(from).map_err(|e| format!("can't read {}: {e}", from.display()))?;
    if keep_existing && fs::symlink_metadata(to).is_ok() {
        return Ok(());
    }
    let ft = m.file_type();
    if ft.is_symlink() {
        let target = fs::read_link(from).map_err(|e| e.to_string())?;
        symlink(&target, to).map_err(|e| format!("can't link {}: {e}", to.display()))
    } else if ft.is_dir() {
        fs::create_dir_all(to).map_err(|e| format!("can't create {}: {e}", to.display()))?;
        for e in fs::read_dir(from).map_err(|e| e.to_string())? {
            // An entry that can't be read is a file that wouldn't be copied.
            let e = e.map_err(|e| format!("can't read {}: {e}", from.display()))?;
            copy_tree(&e.path(), &to.join(e.file_name()), keep_existing)?;
        }
        Ok(())
    } else if ft.is_file() {
        let n = fs::copy(from, to).map_err(|e| format!("can't copy {}: {e}", from.display()))?;
        // The copy is all that is left of the file once the worktree goes.
        let there = fs::metadata(to).map(|m| m.len()).map_err(|e| format!("can't read {}: {e}", to.display()))?;
        if n != m.len() || there != m.len() {
            return Err(format!("the copy of {} came out short", from.display()));
        }
        Ok(())
    } else {
        Ok(()) // sockets and fifos: nothing to keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_dropped_only_when_every_file_of_it_is_still_in_place() {
        let t = tempfile::tempdir().unwrap();
        let (saved, root) = (t.path().join("saved"), t.path().join("root"));
        for d in [&saved, &root] {
            fs::create_dir_all(d.join("conf")).unwrap();
            fs::write(d.join(".env"), "A=1\n").unwrap();
            fs::write(d.join("conf/local.json"), "{}").unwrap();
        }
        let there = || all_still_there(&saved, &root);
        assert!(there());
        fs::write(root.join("conf/local.json"), "[]").unwrap();
        assert!(!there(), "same size, other bytes");
        fs::write(root.join("conf/local.json"), "{}").unwrap();
        fs::remove_file(root.join(".env")).unwrap();
        assert!(!there(), "a file is gone");
    }
}
