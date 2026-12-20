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
        None => cfg.own_trash_dir.as_deref().map(|d| (d, true)),
    }
}

/// Where a removed thing went, in English, and what frees its space: for a line that says
/// a removal was done.
pub fn went(cfg: &Config) -> (&'static str, String) {
    match bin(cfg) {
        Some((_, true)) => ("held by sparekit", format!("deleted after {} days, and the space comes back then", cfg.hold_days)),
        _ => ("moved to the Trash", "the space comes back when the Trash is emptied".into()),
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
/// One removal's folder as a person is told of it: what is in it, how much, and when it
/// is deleted.
#[derive(serde::Serialize)]
pub struct Waiting {
    pub path: PathBuf,
    /// When it was removed, and when it is deleted: seconds since 1970.
    pub since: u64,
    pub goes_at: u64,
    pub bytes: u64,
    /// The names of what is in it.
    pub holds: Vec<String>,
}

/// What is held now, oldest first. Empty on a machine with a trash.
pub fn waiting(cfg: &Config) -> Vec<Waiting> {
    let list: Vec<Held> = list(cfg).into_iter().filter(|h| !h.empty).collect();
    let trees: Vec<crate::size::Tree> = list.iter().map(|h| crate::size::Tree { path: h.path.clone(), frees: true }).collect();
    let sizes = crate::size::measure_all(&trees);
    list.into_iter()
        .zip(sizes)
        .map(|(h, m)| {
            let mut holds: Vec<String> = fs::read_dir(&h.path).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            holds.sort();
            Waiting { goes_at: h.since + cfg.hold_days.max(1) as u64 * 86_400, since: h.since, bytes: m.frees.unwrap_or(m.bytes), holds, path: h.path }
        })
        .collect()
}

/// Delete everything that is held, now: what a person does to a trash by emptying it. The
/// caller has asked them. Each deletion is logged first, as in `expire`.
pub fn empty(cfg: &Config) -> Result<Vec<PathBuf>, String> {
    let now = now_secs();
    let state = crate::state::State::new(&cfg.state_dir);
    let mut gone = vec![];
    for h in list(cfg) {
        if h.empty {
            let _ = fs::remove_dir(&h.path);
            continue;
        }
        state.append_log(&serde_json::json!({"event": "held-deleted", "at": now, "path": h.path, "held_since": h.since, "emptied": true}))?;
        fs::remove_dir_all(&h.path).map_err(|e| format!("couldn't delete {}: {e}", h.path.display()))?;
        gone.push(h.path);
    }
    Ok(gone)
}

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

    /// What is held is listed with its size and the day it goes; emptying deletes it all,
    /// logs each one first, and leaves alone what isn't a removal's folder.
    #[test]
    fn what_is_held_is_listed_and_emptied_only_when_asked() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::isolated(t.path().join("state"));
        fs::create_dir_all(&cfg.state_dir).unwrap();
        let dir = t.path().join("held");
        cfg.own_trash_dir = Some(dir.clone());
        cfg.hold_days = 10;
        let since = now_secs() - 86_400;
        let slot = dir.join(format!("{since}-7"));
        fs::create_dir_all(slot.join("node_modules")).unwrap();
        fs::write(slot.join("node_modules/blob"), vec![1u8; 100_000]).unwrap();
        fs::create_dir_all(dir.join("mine")).unwrap();
        fs::write(dir.join("mine/keep"), "x").unwrap();

        let list = waiting(&cfg);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].since, list[0].goes_at, list[0].holds.clone()), (since, since + 10 * 86_400, vec!["node_modules".to_string()]));
        assert!(list[0].bytes >= 100_000, "{}", list[0].bytes);
        // Looking deletes nothing, and neither does a removal before the days are up.
        assert!(expire(&cfg).is_empty() && slot.exists());

        assert_eq!(empty(&cfg).unwrap(), vec![slot.clone()]);
        assert!(!slot.exists() && dir.join("mine/keep").exists());
        let log = fs::read_to_string(cfg.state_dir.join("log.jsonl")).unwrap();
        assert!(log.contains("held-deleted") && log.contains("\"emptied\":true"), "{log}");
        assert!(waiting(&cfg).is_empty());

        // With a trash there is nothing of sparekit's to list or to empty.
        cfg.trash_dir = Some(t.path().to_path_buf());
        assert!(waiting(&cfg).is_empty() && empty(&cfg).unwrap().is_empty());
    }
}
