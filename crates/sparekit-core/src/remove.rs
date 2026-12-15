//! Removal. Every safety rule in docs/design.md is enforced here:
//! ids from the last scan only, a fresh recheck right before each removal,
//! `git worktree remove` without `--force`, one removal at a time, everything logged,
//! and freed space measured as free space before and after.

use crate::classify::{classify, Ctx};
use crate::config::Config;
use crate::discover::find_one;
use crate::git;
use crate::items::{self, fact_en};
use crate::model::Item;
use crate::state::State;
use crate::util::{free_bytes, iso, now_secs};
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
pub struct ItemResult {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// removed, would-remove (dry run), refused or failed.
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Free space after minus before, on the worktree's volume.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freed_bytes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Where things moved to the Trash went (Android emulators and images).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trashed: Vec<PathBuf>,
    /// Where the worktree's git-ignored files that aren't build output were copied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<PathBuf>,
    /// (from, to) for each move to the Trash, so restore can move it back.
    #[serde(skip)]
    pub moves: Vec<(PathBuf, PathBuf)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoveReport {
    pub dry_run: bool,
    pub results: Vec<ItemResult>,
    /// Sum of the measured per-item gains.
    pub freed_bytes: i64,
}

/// Remove worktrees and other items by id from the last scan. `via` names the surface, for the log.
pub fn remove(cfg: &Config, ids: &[String], dry_run: bool, via: &str) -> Result<RemoveReport, String> {
    let state = State::new(&cfg.state_dir);
    let _lock = state.try_lock()?;
    let scan = state.load_scan()?;
    let age = now_secs().saturating_sub(scan.scanned_at);
    if age > cfg.max_scan_age_secs {
        return Err(format!(
            "The last scan is from {} ({} hours ago). Run a scan again first.",
            scan.scanned_at_iso,
            age / 3600
        ));
    }
    let recheck_cfg = Config {
        measure_size: false,
        // What projects need is read again from the repos the scan looked at.
        build_roots: scan.roots.clone(),
        ..cfg.clone()
    };

    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        let id = id.trim().to_string();
        let mut r = ItemResult {
            id: id.clone(),
            path: None,
            outcome: "refused".into(),
            reason: None,
            freed_bytes: None,
            size_bytes: None,
            trashed: vec![],
            saved: None,
            moves: vec![],
        };
        if !seen.insert(id.clone()) {
            r.reason = Some("listed twice".into());
            results.push(r);
            continue;
        }
        if let Some(old) = scan.items.iter().find(|i| i.id == id) {
            remove_item(&recheck_cfg, &state, dry_run, via, old, &mut r);
            results.push(r);
            continue;
        }
        let Some(old) = scan.worktrees.iter().find(|w| w.id == id) else {
            r.reason = Some("not an id from the last scan".into());
            log(&state, dry_run, &r, via, None);
            results.push(r);
            continue;
        };
        r.path = Some(old.path.clone());
        r.size_bytes = old.size_bytes;
        if !old.removable {
            r.reason = Some(format!("the scan kept it: {}", old.blockers.join("; ")));
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }

        // Recheck right before removing: fresh process list, fresh host data, fresh git.
        let fresh = match find_one(&old.path) {
            Ok(f) => {
                let ctx = Ctx::new(&recheck_cfg);
                classify(&ctx, &f)
            }
            Err(e) => {
                r.reason = Some(format!("changed since the scan: {e}"));
                log(&state, dry_run, &r, via, Some(old));
                results.push(r);
                continue;
            }
        };
        let mut changed = Vec::new();
        if fresh.head != old.head {
            changed.push("it has new commits".to_string());
        }
        if fresh.branch != old.branch {
            changed.push("its branch changed".to_string());
        }
        if fresh.repo != old.repo {
            changed.push("it belongs to a different repo".to_string());
        }
        if !changed.is_empty() {
            r.reason = Some(format!("changed since the scan: {}", changed.join(", ")));
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }
        if !fresh.removable {
            r.reason = Some(format!("not safe now: {}", fresh.blockers.join("; ")));
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }

        if dry_run {
            r.outcome = "would-remove".into();
            results.push(r);
            continue;
        }

        // Copy out what git would delete and no build brings back. No copy, no removal.
        if !fresh.ignored_other.is_empty() {
            if !fresh.keeps_copy {
                r.reason = Some("not safe now: its git-ignored files are too large to keep a copy of".into());
                log(&state, dry_run, &r, via, Some(old));
                results.push(r);
                continue;
            }
            match crate::saved::save(&cfg.state_dir, &id, now_secs(), &old.path, &fresh.ignored_other) {
                Ok(d) => r.saved = Some(d),
                Err(e) => {
                    r.reason = Some(format!("couldn't copy its git-ignored files first: {e}"));
                    log(&state, dry_run, &r, via, Some(old));
                    results.push(r);
                    continue;
                }
            }
        }

        let before = free_bytes(&old.repo);
        let path = old.path.to_string_lossy().into_owned();
        // No --force: git refuses anything it would lose.
        match git::run(&old.repo, &["worktree", "remove", &path]) {
            Ok(_) => {
                std::thread::sleep(Duration::from_millis(300));
                let after = free_bytes(&old.repo);
                r.outcome = "removed".into();
                r.freed_bytes = match (before, after) {
                    (Some(b), Some(a)) => Some(a as i64 - b as i64),
                    _ => None,
                };
            }
            Err(e) => {
                r.outcome = "failed".into();
                r.reason = Some(e);
                if let Some(d) = r.saved.take() {
                    let _ = std::fs::remove_dir_all(d); // The worktree is still there.
                }
            }
        }
        log(&state, dry_run, &r, via, Some(old));
        results.push(r);
    }
    let freed_bytes = results.iter().filter_map(|r| r.freed_bytes).sum();
    Ok(RemoveReport {
        dry_run,
        results,
        freed_bytes,
    })
}

/// The same rules for a simulator, emulator, runtime or image: kept by the scan means
/// refused; a fresh look must find it unchanged and still removable; the removal command
/// comes from that fresh look, never from the saved scan.
fn remove_item(cfg: &Config, state: &State, dry_run: bool, via: &str, old: &Item, r: &mut ItemResult) {
    r.path = old.path.clone();
    r.size_bytes = old.size_bytes;
    if !old.removable {
        let why: Vec<String> = old.blockers.iter().map(fact_en).collect();
        r.reason = Some(format!("the scan kept it: {}", why.join("; ")));
        log_item(state, dry_run, r, via, old);
        return;
    }
    let Some(fresh) = items::find(cfg, old) else {
        r.reason = Some("changed since the scan: it's gone".into());
        log_item(state, dry_run, r, via, old);
        return;
    };
    if fresh.kind != old.kind || fresh.key != old.key || fresh.path != old.path {
        r.reason = Some("changed since the scan: it's a different item now".into());
        log_item(state, dry_run, r, via, old);
        return;
    }
    if fresh.fingerprint != old.fingerprint {
        r.reason = Some("changed since the scan: it was used or changed state".into());
        log_item(state, dry_run, r, via, old);
        return;
    }
    if !fresh.removable {
        let why: Vec<String> = fresh.blockers.iter().map(fact_en).collect();
        r.reason = Some(format!("not safe now: {}", why.join("; ")));
        log_item(state, dry_run, r, via, old);
        return;
    }
    if dry_run {
        r.outcome = "would-remove".into();
        return;
    }
    let probe = old
        .path
        .as_ref()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("/"));
    let before = free_bytes(&probe);
    match items::remove_one(cfg, &fresh) {
        Ok(moved) => {
            std::thread::sleep(Duration::from_millis(300));
            let after = free_bytes(&probe);
            r.outcome = "removed".into();
            r.trashed = moved.iter().map(|(_, to)| to.clone()).collect();
            r.moves = moved;
            r.freed_bytes = match (before, after) {
                (Some(b), Some(a)) => Some(a as i64 - b as i64),
                _ => None,
            };
        }
        Err(e) => {
            r.outcome = "failed".into();
            r.reason = Some(e);
        }
    }
    log_item(state, dry_run, r, via, old);
}

fn log_item(state: &State, dry_run: bool, r: &ItemResult, via: &str, it: &Item) {
    if dry_run {
        return;
    }
    let entry = json!({
        "time": iso(now_secs()),
        "via": via,
        "id": r.id,
        "outcome": r.outcome,
        "reason": r.reason,
        "kind": it.kind,
        "key": it.key,
        "name": it.name,
        "path": it.path,
        "method": it.method,
        "trashed": r.trashed,
        "moves": r.moves,
        "size_bytes": r.size_bytes,
        "freed_bytes": r.freed_bytes,
    });
    if let Err(e) = state.append_log(&entry) {
        eprintln!("sparekit: {e}");
    }
}

fn log(state: &State, dry_run: bool, r: &ItemResult, via: &str, w: Option<&crate::model::Worktree>) {
    if dry_run {
        return; // The log records what was done, not what was looked at.
    }
    let now = now_secs();
    let entry = json!({
        "time": iso(now),
        "via": via,
        "id": r.id,
        "outcome": r.outcome,
        "reason": r.reason,
        "kind": "worktree",
        "path": w.map(|w| &w.path),
        "repo": w.map(|w| &w.repo),
        "branch": w.and_then(|w| w.branch.as_ref()),
        "head": w.map(|w| &w.head),
        "saved": r.saved,
        "size_bytes": r.size_bytes,
        "freed_bytes": r.freed_bytes,
    });
    // A log that can't be written must not hide a removal that happened; report it.
    if let Err(e) = state.append_log(&entry) {
        eprintln!("sparekit: {e}");
    }
}
