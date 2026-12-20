//! Removal. Every safety rule in docs/design.md is enforced here:
//! ids from the last scan only, a fresh recheck right before each removal,
//! `git worktree remove` without `--force`, one removal at a time, everything logged,
//! and freed space measured as free space before and after.
//!
//! Two more, from the review of 2026-12-16: nothing is removed unless the log took a line
//! saying it is about to be (so `restore` always knows), and an approval holds only for
//! the state the user was shown (a token), whatever scan came in between.

use crate::classify::{classify, Ctx};
use crate::config::Config;
use crate::discover::find_one;
use crate::git;
use crate::items::{self, fact_en};
use crate::model::Resource;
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
    /// What keeps it, as data, when that is the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub because: Vec<crate::model::Fact>,
    /// Free space after minus before, on the worktree's volume.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freed_bytes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The least it gives back, as the scan measured it.
    #[serde(skip)]
    pub frees_bytes: Option<u64>,
    /// Where things moved to the Trash went (Android emulators and images).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trashed: Vec<PathBuf>,
    /// Where the worktree's git-ignored files that aren't build output were copied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<PathBuf>,
    /// (from, to) for each move to the Trash, so restore can move it back.
    #[serde(skip)]
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// What a dry run saw. `remove_approved` removes only if a fresh look gives the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Ties the log's "removing" line to the line with the result.
    #[serde(skip)]
    pub op: Option<String>,
    #[serde(skip)]
    pub saved_files: Option<usize>,
    /// What was checked right after the removal: the proof of what is kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<crate::proof::Check>,
}

/// FNV-1a over the parts, so a token says nothing about what it was made from.
fn token_of(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parts.iter().flat_map(|p| p.bytes().chain(std::iter::once(0))) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

const CHANGED_SINCE_ASKED: &str = "changed since you were asked about it: look at it again";
const NO_LOG: &str = "the log can't be written, so restore couldn't know about it; nothing was removed";

pub(crate) fn new_op(id: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{id}-{nanos}")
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
    cfg.can_change()?;
    if !dry_run {
        crate::own_trash::expire(cfg);
    }
    let list: Vec<(String, Option<String>)> = ids.iter().map(|i| (i.clone(), None)).collect();
    run(cfg, &list, dry_run, via)
}

/// Remove what the user approved: each (id, token) from a dry run they were shown. An item
/// that no longer gives that token is refused, even when a newer scan would allow it.
pub fn remove_approved(cfg: &Config, approved: &[(String, String)], via: &str) -> Result<RemoveReport, String> {
    cfg.can_change()?;
    crate::own_trash::expire(cfg);
    let list: Vec<(String, Option<String>)> = approved.iter().map(|(i, t)| (i.clone(), Some(t.clone()))).collect();
    run(cfg, &list, false, via)
}

fn run(cfg: &Config, ids: &[(String, Option<String>)], dry_run: bool, via: &str) -> Result<RemoveReport, String> {
    if let Some(e) = &cfg.settings_error {
        return Err(format!("Your settings can't be read, and they may keep more than the defaults do. Nothing is removed until they read again. {e}"));
    }
    let state = State::new(&cfg.state_dir);
    let _lock = state.try_lock()?;
    let scan = state.scan_to_act_on()?;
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
    for (id, want) in ids {
        let id = id.trim().to_string();
        let want = want.as_deref();
        let mut r = ItemResult {
            id: id.clone(),
            path: None,
            outcome: "refused".into(),
            reason: None,
            because: vec![],
            freed_bytes: None,
            size_bytes: None,
            frees_bytes: None,
            trashed: vec![],
            saved: None,
            moves: vec![],
            token: None,
            op: None,
            saved_files: None,
            checks: vec![],
        };
        if !seen.insert(id.clone()) {
            r.reason = Some("listed twice".into());
            results.push(r);
            continue;
        }
        if scan.shared_id(&id) {
            r.reason = Some("more than one thing in the last scan has this id: scan again".into());
            log(&state, dry_run, &r, via, None);
            results.push(r);
            continue;
        }
        // Turned off since the scan: the settings say now, not the scan.
        if let Some(kind) = scan.items.iter().chain(&scan.worktrees).find(|i| i.id == id).map(|i| i.kind.as_str()).filter(|k| cfg.off(k)) {
            r.reason = Some(format!("{kind} is turned off in your settings"));
            log(&state, dry_run, &r, via, None);
            results.push(r);
            continue;
        }
        if let Some(old) = scan.items.iter().find(|i| i.id == id) {
            remove_item(&recheck_cfg, &state, dry_run, via, old, want, &mut r);
            results.push(r);
            continue;
        }
        let Some(old) = scan.worktrees.iter().find(|w| w.id == id) else {
            r.reason = Some("not an id from the last scan".into());
            log(&state, dry_run, &r, via, None);
            results.push(r);
            continue;
        };
        r.path = old.path.clone();
        r.size_bytes = old.size_bytes;
    r.frees_bytes = old.frees_bytes;
        if !old.removable {
            r.reason = Some(format!("the scan kept it: {}", old.why().join("; ")));
            r.because = old.holdings.clone();
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }

        // Recheck right before removing: fresh process list, fresh host data, fresh git.
        let _look = crate::hosts::one_look();
        let fresh = match find_one(old.dir()) {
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
        if fresh.wt().head != old.wt().head {
            changed.push("it has new commits".to_string());
        }
        if fresh.wt().branch != old.wt().branch {
            changed.push("its branch changed".to_string());
        }
        if fresh.wt().repo != old.wt().repo {
            changed.push("it belongs to a different repo".to_string());
        }
        if changed.is_empty() && fresh.fingerprint != old.fingerprint {
            changed.push("it isn't the worktree the scan saw".to_string());
        }
        if !changed.is_empty() {
            r.reason = Some(format!("changed since the scan: {}", changed.join(", ")));
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }
        if !fresh.removable {
            r.reason = Some(format!("not safe now: {}", fresh.why().join("; ")));
            r.because = fresh.holdings.clone();
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }

        let token = token_of(&[
            &id,
            &fresh.wt().head,
            fresh.wt().branch.as_deref().unwrap_or(""),
            &fresh.wt().repo.to_string_lossy(),
            &fresh.wt().ignored_other.join("\n"),
        ]);
        if want.is_some_and(|w| w != token) {
            r.reason = Some(CHANGED_SINCE_ASKED.into());
            log(&state, dry_run, &r, via, Some(old));
            results.push(r);
            continue;
        }
        r.token = Some(token);
        if dry_run {
            r.outcome = "would-remove".into();
            results.push(r);
            continue;
        }

        // Copy out what git would delete and no build brings back. No copy, no removal.
        if !fresh.wt().ignored_other.is_empty() {
            if !fresh.wt().keeps_copy {
                r.reason = Some("not safe now: its git-ignored files are too large to keep a copy of".into());
                log(&state, dry_run, &r, via, Some(old));
                results.push(r);
                continue;
            }
            match crate::saved::save(&cfg.state_dir, &id, now_secs(), old.dir(), &fresh.wt().ignored_other) {
                Ok(d) => {
                    r.saved_files = Some(crate::saved::count_files(&d));
                    r.saved = Some(d);
                }
                Err(e) => {
                    r.reason = Some(format!("couldn't copy its git-ignored files first: {e}"));
                    log(&state, dry_run, &r, via, Some(old));
                    results.push(r);
                    continue;
                }
            }
        }

        // Say it first: a removal the log doesn't know is one restore can't undo.
        r.op = Some(new_op(&id));
        r.outcome = "removing".into();
        if let Err(e) = try_log(&state, &r, via, Some(old)) {
            eprintln!("sparekit: {e}");
            r.outcome = "refused".into();
            r.reason = Some(NO_LOG.into());
            if let Some(d) = r.saved.take() {
                let _ = std::fs::remove_dir_all(d);
            }
            results.push(r);
            continue;
        }
        r.outcome = "refused".into();

        // Measured on the worktree's own volume, which can be another than its repo's: the
        // folder above it stays.
        let volume = old.dir().parent().unwrap_or(old.dir()).to_path_buf();
        let before = free_bytes(&volume);
        let path = old.dir().to_string_lossy().into_owned();
        // No --force: git refuses anything it would lose.
        match git::run(&old.wt().repo, &["worktree", "remove", &path]) {
            Ok(_) => {
                std::thread::sleep(Duration::from_millis(300));
                let after = free_bytes(&volume);
                r.outcome = "removed".into();
                r.freed_bytes = match (before, after) {
                    (Some(b), Some(a)) => Some(a as i64 - b as i64),
                    _ => None,
                };
                r.checks = crate::proof::worktree_removed(
                    old.dir(),
                    &old.wt().repo,
                    fresh.wt().branch.as_deref(),
                    &fresh.wt().head,
                    r.saved.as_deref(),
                    r.saved_files,
                );
            }
            // git can take the folder and fail after, on its own record of the worktree. So an
            // error doesn't say the worktree is still there: look, and keep the copy unless
            // every file of it is where it was.
            Err(e) if std::fs::symlink_metadata(old.dir()).is_err() => {
                r.outcome = "removed".into();
                r.reason = Some(format!("git removed the folder and then said: {e}"));
                r.checks = crate::proof::worktree_removed(
                    old.dir(),
                    &old.wt().repo,
                    fresh.wt().branch.as_deref(),
                    &fresh.wt().head,
                    r.saved.as_deref(),
                    r.saved_files,
                );
            }
            Err(e) => {
                r.outcome = "failed".into();
                r.reason = Some(e);
                match r.saved.take() {
                    Some(d) if crate::saved::all_still_there(&d, old.dir()) => {
                        let _ = std::fs::remove_dir_all(d);
                        r.saved_files = None;
                    }
                    Some(d) => {
                        let e = r.reason.take().unwrap_or_default();
                        r.reason = Some(format!(
                            "{e}; some of its git-ignored files are no longer in it, and the copy sparekit made first is kept in {}",
                            crate::util::tilde(&d)
                        ));
                        r.saved = Some(d);
                    }
                    None => {}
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
fn remove_item(cfg: &Config, state: &State, dry_run: bool, via: &str, old: &Resource, want: Option<&str>, r: &mut ItemResult) {
    r.path = old.path.clone();
    r.size_bytes = old.size_bytes;
    r.frees_bytes = old.frees_bytes;
    if !old.removable {
        let why: Vec<String> = old.holdings.iter().map(fact_en).collect();
        r.because = old.holdings.clone();
        r.reason = Some(format!("the scan kept it: {}", why.join("; ")));
        log_item(state, dry_run, r, via, old);
        return;
    }
    if let Some(k) = crate::settings::kept_item(cfg, old) {
        r.reason = Some(format!("your settings always keep {}", crate::util::tilde(k)));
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
        let why: Vec<String> = fresh.holdings.iter().map(fact_en).collect();
        r.because = fresh.holdings.clone();
        r.reason = Some(format!("not safe now: {}", why.join("; ")));
        log_item(state, dry_run, r, via, old);
        return;
    }
    if let Some(k) = crate::settings::kept_item(cfg, &fresh) {
        r.reason = Some(format!("your settings always keep {}", crate::util::tilde(k)));
        log_item(state, dry_run, r, via, old);
        return;
    }
    // A claim may have come since the scan.
    if let Some(f) = crate::claims::load(cfg).on_item(&fresh) {
        r.reason = Some(format!("not safe now: {}", fact_en(&f)));
        r.because = vec![f];
        log_item(state, dry_run, r, via, old);
        return;
    }
    let place = fresh.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let token = token_of(&[&fresh.id, &fresh.kind, &fresh.key, &place, &fresh.fingerprint, fresh.method.as_str()]);
    if want.is_some_and(|w| w != token) {
        r.reason = Some(CHANGED_SINCE_ASKED.into());
        log_item(state, dry_run, r, via, old);
        return;
    }
    r.token = Some(token);
    if dry_run {
        r.outcome = "would-remove".into();
        return;
    }
    let plan = match items::trash_plan(cfg, &fresh) {
        Ok(p) => p,
        Err(e) => {
            r.reason = Some(e);
            log_item(state, dry_run, r, via, old);
            return;
        }
    };
    r.op = Some(new_op(&r.id));
    r.outcome = "removing".into();
    r.moves = plan.clone();
    if let Err(e) = try_log_item(state, r, via, old) {
        eprintln!("sparekit: {e}");
        r.outcome = "refused".into();
        r.reason = Some(NO_LOG.into());
        r.moves = vec![];
        return;
    }
    r.outcome = "refused".into();
    r.moves = vec![];
    let probe = old
        .path
        .as_ref()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("/"));
    let before = free_bytes(&probe);
    // For build output: what git sees in the checkout, to show after that it is the same.
    let build = fresh.kind == "build-dir" || fresh.kind == crate::worktree_builds::KIND;
    let checkout = fresh.path.as_deref().filter(|_| build).and_then(crate::holders::checkout).map(|p| p.to_path_buf());
    let seen = checkout.as_deref().and_then(crate::proof::status);
    match items::remove_one(cfg, &fresh, &plan) {
        Ok(moved) => {
            if let Some(p) = fresh.path.as_deref().filter(|_| build) {
                r.checks = crate::proof::build_removed(p, checkout.as_deref(), seen.as_deref());
            }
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

fn log_item(state: &State, dry_run: bool, r: &ItemResult, via: &str, it: &Resource) {
    if dry_run {
        return;
    }
    if let Err(e) = try_log_item(state, r, via, it) {
        eprintln!("sparekit: {e}");
    }
}

fn try_log_item(state: &State, r: &ItemResult, via: &str, it: &Resource) -> Result<(), String> {
    let entry = json!({
        "op": r.op,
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
        "frees_bytes": r.frees_bytes,
        "freed_bytes": r.freed_bytes,
        "checks": r.checks,
    });
    state.append_log(&entry)
}

fn log(state: &State, dry_run: bool, r: &ItemResult, via: &str, w: Option<&crate::model::Worktree>) {
    if dry_run {
        return; // The log records what was done, not what was looked at.
    }
    // A result that can't be written is still on record as "removing"; say so.
    if let Err(e) = try_log(state, r, via, w) {
        eprintln!("sparekit: {e}");
    }
}

fn try_log(state: &State, r: &ItemResult, via: &str, w: Option<&crate::model::Worktree>) -> Result<(), String> {
    let now = now_secs();
    let entry = json!({
        "op": r.op,
        "saved_files": r.saved_files,
        "time": iso(now),
        "via": via,
        "id": r.id,
        "outcome": r.outcome,
        "reason": r.reason,
        "kind": "worktree",
        "path": w.map(|w| &w.path),
        "repo": w.map(|w| &w.wt().repo),
        "branch": w.and_then(|w| w.wt().branch.as_ref()),
        "head": w.map(|w| &w.wt().head),
        "saved": r.saved,
        "size_bytes": r.size_bytes,
        "frees_bytes": r.frees_bytes,
        "freed_bytes": r.freed_bytes,
        "checks": r.checks,
        "name": w.and_then(|w| w.dir().file_name()).map(|n| n.to_string_lossy().into_owned()),
    });
    state.append_log(&entry)
}
