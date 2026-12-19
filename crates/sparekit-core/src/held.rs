//! Where removed things wait on a machine with no trash: a folder of sparekit's own. Each
//! removal gets a folder named by its time, and `restore` moves it back from there as it
//! does from a trash. After `hold_days` the folder is deleted: the one place where sparekit
//! deletes for good something that was the user's, and only what it moved there itself.

use crate::config::Config;
use crate::platform::only_mine;
use crate::util::now_secs;
use std::fs;
use std::path::{Path, PathBuf};

/// Where a removed thing goes, and whether that is sparekit's own folder. The system's
/// trash when there is one; None when there is neither.
pub fn bin(cfg: &Config) -> Option<(&Path, bool)> {
    match cfg.trash_dir.as_deref().filter(|d| d.is_dir()) {
        Some(d) => Some((d, false)),
        None => cfg.held_dir.as_deref().map(|d| (d, true)),
    }
}

/// A folder for one removal: `<seconds>-<process>`, and a number when that is taken.
pub fn slot(dir: &Path) -> PathBuf {
    let name = format!("{}-{}", now_secs(), std::process::id());
    let mut to = dir.join(&name);
    let mut n = 1;
    while fs::symlink_metadata(&to).is_ok() {
        n += 1;
        to = dir.join(format!("{name}-{n}"));
    }
    to
}

/// Make a removal's folder, and the holding folder above it, for their owner only.
pub fn make(slot: &Path) -> Result<(), String> {
    fs::create_dir_all(slot).map_err(|e| format!("couldn't make {}: {e}", slot.display()))?;
    for d in [slot.parent(), Some(slot)].into_iter().flatten() {
        only_mine(d, 0o700);
    }
    Ok(())
}

/// When a removal's folder was made, by its name. None for anything sparekit didn't name.
fn made(name: &str) -> Option<u64> {
    let mut parts = name.split('-');
    let at = parts.next()?.parse().ok()?;
    let rest: Vec<&str> = parts.collect();
    ((1..=2).contains(&rest.len()) && rest.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))).then_some(at)
}

/// A removal's folder and what is in it.
pub struct Held {
    pub path: PathBuf,
    pub since: u64,
    pub empty: bool,
}

/// What waits in the holding folder. Only real folders that carry a removal's name: a link,
/// a file, or a folder someone else put there is never sparekit's to delete.
pub fn list(cfg: &Config) -> Vec<Held> {
    let Some((dir, true)) = bin(cfg) else { return vec![] };
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let mut out: Vec<Held> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let since = made(e.file_name().to_str()?)?;
            let empty = fs::read_dir(e.path()).ok()?.next().is_none();
            Some(Held { path: e.path(), since, empty })
        })
        .collect();
    out.sort_by_key(|h| h.since);
    out
}

/// Delete what has waited `hold_days`, and the folders a restore emptied. Each deletion is
/// written to the log first; one that can't be written isn't made. Returns what was deleted.
pub fn expire(cfg: &Config) -> Vec<PathBuf> {
    let now = now_secs();
    let limit = cfg.hold_days.max(1) as u64 * 86_400;
    let state = crate::state::State::new(&cfg.state_dir);
    let mut gone = vec![];
    for h in list(cfg) {
        if h.empty {
            let _ = fs::remove_dir(&h.path);
            continue;
        }
        // A time ahead of the clock is no proof of age.
        if h.since > now || now - h.since < limit {
            continue;
        }
        let line = serde_json::json!({"event": "held-deleted", "at": now, "path": h.path, "held_since": h.since, "hold_days": cfg.hold_days});
        if let Err(e) = state.append_log(&line) {
            eprintln!("sparekit: {e}");
            break;
        }
        match fs::remove_dir_all(&h.path) {
            Ok(()) => gone.push(h.path),
            Err(e) => eprintln!("sparekit: couldn't delete {}: {e}", h.path.display()),
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_removals_own_name_gives_a_time() {
        assert_eq!(made("1700000000-412"), Some(1_700_000_000));
        assert_eq!(made("1700000000-412-2"), Some(1_700_000_000));
        for no in ["1700000000", "node_modules", "1700000000-", "-412", "1700000000-x", "1700000000-1-2-3", "17e5-1", " 1700000000-1"] {
            assert_eq!(made(no), None, "{no}");
        }
    }
}
