//! Putting back what sparekit removed, from the removal log.
//!
//! A worktree comes back from its branch (`git worktree add`), with the git-ignored files
//! sparekit copied out; its build folders don't. Android emulators and images come back
//! from the Trash while they are still in it. A simulator or runtime deleted with simctl
//! can't come back: Xcode makes or downloads it again.

use crate::config::Config;
use crate::git;
use crate::state::State;
use crate::util::{iso, now_secs, tilde};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// One removal from the log that hasn't been restored.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Removed {
    pub id: String,
    /// This removal and no other: the same resource can have been removed, restored and
    /// removed again. What `restore` is best given.
    pub removal: String,
    /// When it was removed (ISO 8601, as in the log).
    pub time: String,
    /// worktree, sim-device, sim-runtime, android-avd or android-image.
    pub kind: String,
    pub name: String,
    pub path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<PathBuf>,
    /// How many files were copied out before the removal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_files: Option<u64>,
    /// Why it can only come back in part: the copy of its git-ignored files is gone or short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partly: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// Whether restore can bring it back now, and if not, why.
    pub restorable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RestoreResult {
    pub id: String,
    /// restored, restored-partly (the reason says what is missing), refused or failed.
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What came back and what didn't, in plain words.
    pub notes: Vec<String>,
    /// What was checked on disk and in git right after: the proof of what came back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<crate::proof::Check>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn moves_of(e: &Value) -> Vec<(PathBuf, PathBuf)> {
    e.get("moves").and_then(|m| serde_json::from_value(m.clone()).ok()).unwrap_or_default()
}

fn went(from: &std::path::Path, to: &std::path::Path) -> bool {
    fs::symlink_metadata(from).is_err() && fs::symlink_metadata(to).is_ok()
}

/// Removals in the log that weren't restored since, newest first.
/// The handle of one removal in the log: the operation it was, or for a line written before
/// operations were, its resource and time.
pub fn removal_of(e: &Value) -> Option<String> {
    s(e, "op").or_else(|| Some(format!("{}@{}", s(e, "id")?, s(e, "time")?)))
}

/// Whether a "restored" line in the log is about this removal.
pub fn brought_back(restored: &Value, removal: &str, id: &str, time: &str) -> bool {
    s(restored, "outcome").as_deref() == Some("restored")
        && match s(restored, "op") {
            Some(op) => op == removal,
            None => s(restored, "id").as_deref() == Some(id) && s(restored, "removed_at").as_deref() == Some(time),
        }
}

pub fn removed(cfg: &Config) -> Result<Vec<Removed>, String> {
    let entries: Vec<Value> = State::new(&cfg.state_dir).read_log()?;
    let mut out = Vec::new();
    // A "removing" line with no result after it: sparekit stopped in the middle, or the
    // result couldn't be written. If the worktree is gone, or any part of the item is in
    // the Trash where the line says it would go, it was removed.
    let unfinished = |e: &Value| {
        let Some(op) = s(e, "op") else { return false };
        s(e, "outcome").as_deref() == Some("removing")
            && !entries.iter().any(|x| s(x, "op").as_deref() == Some(&op) && s(x, "outcome").as_deref() != Some("removing"))
            && match s(e, "kind").as_deref() {
                Some("worktree") => s(e, "path").is_some_and(|p| fs::symlink_metadata(p).is_err()),
                _ => moves_of(e).iter().any(|(from, to)| went(from, to)),
            }
    };
    for e in entries.iter().filter(|e| s(e, "outcome").as_deref() == Some("removed") || unfinished(e)) {
        let (Some(id), Some(time), Some(removal)) = (s(e, "id"), s(e, "time"), removal_of(e)) else { continue };
        if entries.iter().any(|x| brought_back(x, &removal, &id, &time)) {
            continue;
        }
        let kind = s(e, "kind").unwrap_or_else(|| "worktree".into());
        let path = s(e, "path").map(PathBuf::from);
        let mut moves = moves_of(e);
        if s(e, "outcome").as_deref() == Some("removing") {
            moves.retain(|(from, to)| went(from, to)); // What didn't get to go is still there.
        }
        let mut r = Removed {
            name: s(e, "name")
                .or_else(|| path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| id.clone()),
            id,
            removal,
            time,
            kind,
            path,
            repo: s(e, "repo").map(PathBuf::from),
            branch: s(e, "branch"),
            head: s(e, "head"),
            saved: s(e, "saved").map(PathBuf::from),
            saved_files: e.get("saved_files").and_then(Value::as_u64),
            partly: None,
            moves,
            restorable: false,
            why_not: None,
        };
        r.why_not = not_here(cfg, &r).or_else(|| why_not(&r));
        r.partly = missing_copy(&r);
        r.restorable = r.why_not.is_none();
        out.push(r);
    }
    out.reverse();
    Ok(out)
}

/// What of the copied-out files is no longer there to put back.
fn missing_copy(r: &Removed) -> Option<String> {
    let saved = r.saved.as_ref()?;
    if !saved.is_dir() {
        return Some(format!("the copy of its git-ignored files is gone from {}, so they don't come back", tilde(saved)));
    }
    let (have, had) = (crate::saved::count_files(saved) as u64, r.saved_files?);
    (have < had).then(|| format!("only {have} of the {had} git-ignored files copied to {} are still there", tilde(saved)))
}

/// The method a removal of this kind was carried out by.
fn method_of(kind: &str) -> crate::model::Method {
    use crate::model::Method;
    match kind {
        "worktree" => Method::Worktree,
        "sim-device" => Method::SimctlDelete,
        "sim-runtime" => Method::SimctlRuntimeDelete,
        "rust-toolchain" => Method::RustupUninstall,
        _ => Method::Trash,
    }
}

/// Why this system can't bring it back, if it can't: its gates, or what it carries out.
/// What no system brings back is said by `why_not`, in the words of the tool that removed it.
fn not_here(cfg: &Config, r: &Removed) -> Option<String> {
    match cfg.can_back(&r.kind, method_of(&r.kind)) {
        crate::platform::Can::No("not_back") | crate::platform::Can::Yes => None,
        crate::platform::Can::No(_) => Some(format!("sparekit doesn't bring back this kind on {}", crate::platform::OS)),
    }
}

fn why_not(r: &Removed) -> Option<String> {
    match r.kind.as_str() {
        "worktree" => {
            let path = r.path.as_ref()?;
            if fs::symlink_metadata(path).is_ok() {
                return Some(format!("something is already at {}", tilde(path)));
            }
            let Some(repo) = &r.repo else { return Some("the log doesn't name its repo".into()) };
            if !repo.is_dir() {
                return Some(format!("its repo {} is gone", tilde(repo)));
            }
            let branch_ok = r
                .branch
                .as_ref()
                .is_some_and(|b| git::ok(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]));
            let head_ok = r
                .head
                .as_ref()
                .is_some_and(|h| !h.is_empty() && git::ok(repo, &["cat-file", "-e", &format!("{h}^{{commit}}")]));
            if !branch_ok && !head_ok {
                return Some("neither its branch nor its last commit is in the repo any more".into());
            }
            None
        }
        "sim-device" => Some("xcrun simctl delete can't be undone: make a new simulator in Xcode (Window > Devices and Simulators)".into()),
        "sim-runtime" => Some("xcrun simctl runtime delete can't be undone: download it again in Xcode (Settings > Components)".into()),
        "rust-toolchain" => Some("rustup toolchain uninstall can't be undone: `rustup toolchain install` downloads it again".into()),
        _ if r.moves.is_empty() => Some("the log doesn't say where it was moved".into()),
        _ => {
            for (from, to) in &r.moves {
                if fs::symlink_metadata(to).is_err() {
                    return Some(format!("{} isn't in the Trash any more", tilde(to)));
                }
                if fs::symlink_metadata(from).is_ok() {
                    return Some(format!("something is already at {}", tilde(from)));
                }
            }
            None
        }
    }
}

/// Restore removals: each given by its removal handle, or by the resource's id, which means
/// the newest removal of it not yet restored.
pub fn restore(cfg: &Config, ids: &[String], via: &str) -> Result<Vec<RestoreResult>, String> {
    cfg.can_change()?;
    let state = State::new(&cfg.state_dir);
    let _lock = state.try_lock()?;
    let all = removed(cfg)?;
    let mut out = Vec::new();
    for id in ids {
        let id = id.trim();
        let mut res = RestoreResult { id: id.into(), outcome: "refused".into(), path: None, reason: None, notes: vec![], checks: vec![] };
        let Some(r) = all.iter().find(|r| r.removal == id).or_else(|| all.iter().find(|r| r.id == id)) else {
            res.reason = Some("nothing removed by sparekit with this id is waiting to be restored".into());
            out.push(res);
            continue;
        };
        res.path = r.path.clone();
        // Bringing back is a method too: asked of this system before anything else.
        if let Some(w) = not_here(cfg, r) {
            res.reason = Some(w);
            out.push(res);
            continue;
        }
        // Check again now: the list above may be a moment old.
        if let Some(w) = why_not(r) {
            res.reason = Some(w);
            out.push(res);
            continue;
        }
        // Looked at before anything is put back: afterwards the copy is used up.
        let partly = missing_copy(r);
        let done = if r.kind == "worktree" {
            restore_worktree(r, &mut res.notes).map(|copied| {
                let path = r.path.as_deref().unwrap_or(std::path::Path::new(""));
                // A branch that is gone comes back detached: that is said, not a failed check.
                let branch = r.branch.as_deref().filter(|_| !res.notes.iter().any(|n| n.contains("is gone")));
                crate::proof::worktree_restored(path, branch, r.head.as_deref(), r.saved_files, &copied)
            })
        } else {
            restore_moves(r).map(|()| crate::proof::moved_back(&r.moves))
        };
        let done = done.map(|c| res.checks = c);
        match done {
            Ok(()) => match &partly {
                None => res.outcome = "restored".into(),
                Some(p) => {
                    res.outcome = "restored-partly".into();
                    res.reason = Some(p.clone());
                }
            },
            Err(e) => {
                res.outcome = "failed".into();
                res.reason = Some(e);
            }
        }
        if res.outcome.starts_with("restored") {
            let entry = json!({
                "time": iso(now_secs()), "via": via, "id": r.id, "op": r.removal, "outcome": "restored",
                "removed_at": r.time, "kind": r.kind, "path": r.path, "notes": res.notes, "partly": partly, "checks": res.checks,
            });
            if let Err(e) = state.append_log(&entry) {
                eprintln!("sparekit: {e}");
            }
        }
        out.push(res);
    }
    Ok(out)
}

/// Puts it back; gives the files of the copy as they were before it was used up.
fn restore_worktree(r: &Removed, notes: &mut Vec<String>) -> Result<Vec<(PathBuf, u64)>, String> {
    let path = r.path.as_ref().ok_or("no path")?;
    let repo = r.repo.as_ref().ok_or("no repo")?;
    let p = path.to_string_lossy().into_owned();
    let branch = r
        .branch
        .as_ref()
        .filter(|b| git::ok(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]));
    // A removal git didn't finish leaves its record of the worktree behind, and git then
    // refuses to add one at the same path. The record of a folder that is gone is all that
    // is overridden: a branch checked out somewhere else is still refused.
    let stale = git::run(repo, &["worktree", "list", "--porcelain"]).is_ok_and(|l| {
        let mut all = l.split("\n\n").map(|w| (w.lines().next().and_then(|x| x.strip_prefix("worktree ")), w));
        let here = all.clone().any(|(at, _)| at.is_some_and(|at| Path::new(at) == path.as_path()));
        let taken = r.branch.as_ref().is_some_and(|b| {
            let line = format!("branch refs/heads/{b}");
            all.any(|(at, w)| at.is_some_and(|at| Path::new(at) != path.as_path()) && w.lines().any(|x| x == line))
        });
        here && !taken
    });
    let add: &[&str] = if stale { &["worktree", "add", "-f"] } else { &["worktree", "add"] };
    match branch {
        Some(b) => {
            git::run(repo, &[add, &[&p, b]].concat())?;
            notes.push(format!("Checked out branch {b} again."));
        }
        None => {
            let h = r.head.as_deref().ok_or("no commit to restore")?;
            git::run(repo, &[add, &["--detach", &p, h]].concat())?;
            notes.push(match &r.branch {
                Some(b) => format!("Branch {b} is gone, so it's back at its last commit, detached."),
                None => "Back at its last commit, detached, as it was.".into(),
            });
        }
    }
    let mut back = Vec::new();
    if let Some(saved) = &r.saved {
        if saved.is_dir() {
            back = crate::proof::listing(saved);
            let (put, skipped) = crate::saved::put_back(saved, path)?;
            notes.push(format!("Put back {put} git-ignored item(s) sparekit had copied out."));
            if skipped > 0 {
                notes.push(format!("Skipped {skipped} that the branch already has; the copy stays in {}.", tilde(saved)));
            } else {
                let _ = fs::remove_dir_all(saved);
            }
        } else {
            notes.push(format!("The copy of its git-ignored files is gone from {}.", tilde(saved)));
        }
    }
    notes.push("Build folders (node_modules, target, …) don't come back: build or install again.".into());
    Ok(back)
}

fn restore_moves(r: &Removed) -> Result<(), String> {
    for (from, to) in &r.moves {
        if let Some(parent) = from.parent() {
            if !parent.is_dir() {
                return Err(format!("{} is gone", tilde(parent)));
            }
        }
        fs::rename(to, from).map_err(|e| format!("couldn't move {} back: {e}", tilde(to)))?;
        crate::platform::untrashed(to);
    }
    Ok(())
}

