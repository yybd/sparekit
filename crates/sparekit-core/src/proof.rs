//! The receipt: what sparekit checked after it removed or restored something, so "your
//! work is kept" and "it came back" are measured, not promised. Each check is looked at
//! on disk or asked of git after the fact, and written to the log with its result.

use crate::config::Config;
use crate::git;
use crate::state::State;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Check {
    pub code: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
}

fn check(code: &str, ok: bool, args: &[(&str, String)]) -> Check {
    Check { code: code.into(), ok, args: args.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
}

fn short(h: &str) -> String {
    h.chars().take(10).collect()
}

/// After a worktree was removed: the folder is gone, and what was the user's is still there.
pub fn worktree_removed(path: &Path, repo: &Path, branch: Option<&str>, head: &str, saved: Option<&Path>, saved_files: Option<usize>) -> Vec<Check> {
    let mut v = vec![check("gone", std::fs::symlink_metadata(path).is_err(), &[])];
    if !head.is_empty() {
        let there = git::ok(repo, &["cat-file", "-e", &format!("{head}^{{commit}}")]);
        v.push(check("commit_kept", there, &[("commit", short(head))]));
    }
    if let Some(b) = branch {
        let at = git::run(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).ok();
        let same = at.as_deref().map(str::trim) == Some(head);
        v.push(check("branch_kept", same, &[("branch", b.to_string())]));
    }
    if let (Some(dir), Some(n)) = (saved, saved_files) {
        let have = crate::saved::count_files(dir);
        v.push(check("copied", have == n && n > 0, &[("n", n.to_string()), ("have", have.to_string())]));
    }
    v
}

/// What git says is changed or untracked in a checkout, to compare before and after.
pub fn status(checkout: &Path) -> Option<String> {
    git::run(checkout, &["status", "--porcelain", "--untracked-files=all"]).ok()
}

/// After build output was removed: it is gone, and git sees the checkout exactly as before.
pub fn build_removed(path: &Path, checkout: Option<&Path>, before: Option<&str>) -> Vec<Check> {
    let mut v = vec![check("gone", std::fs::symlink_metadata(path).is_err(), &[])];
    if let (Some(c), Some(b)) = (checkout, before) {
        let after = status(c);
        let n = b.lines().filter(|l| !l.is_empty()).count();
        v.push(check("files_same", after.as_deref() == Some(b), &[("n", n.to_string())]));
    }
    v
}

/// After a worktree was restored: it is at the commit and on the branch it had, and the
/// copied files are back.
pub fn worktree_restored(path: &Path, branch: Option<&str>, head: Option<&str>, expected_files: Option<u64>, copied: &[(PathBuf, u64)]) -> Vec<Check> {
    let mut v = vec![check("back", path.join(".git").exists(), &[])];
    let now = git::run(path, &["rev-parse", "HEAD"]).ok().map(|s| s.trim().to_string());
    if let Some(h) = head.filter(|h| !h.is_empty()) {
        let same = now.as_deref() == Some(h);
        v.push(check(
            "commit_back",
            same,
            &[("commit", short(h)), ("now", now.as_deref().map(short).unwrap_or_default())],
        ));
    }
    if let Some(b) = branch {
        let on = git::run(path, &["symbolic-ref", "--short", "-q", "HEAD"]).ok().map(|s| s.trim().to_string());
        v.push(check("branch_back", on.as_deref() == Some(b), &[("branch", b.to_string())]));
    }
    if let Some(n) = expected_files.filter(|n| *n > 0) {
        // Each file of the copy, looked for where it belongs, with the size it had.
        let got = copied
            .iter()
            .filter(|(rel, size)| std::fs::symlink_metadata(path.join(rel)).is_ok_and(|m| m.is_symlink() || m.len() == *size))
            .count() as u64;
        v.push(check("files_back", got >= n, &[("n", n.to_string()), ("got", got.to_string())]));
    }
    v
}

/// Every file under `dir` with its size, relative to it. Links are listed, not followed.
pub fn listing(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        for e in std::fs::read_dir(dir.join(&rel)).into_iter().flatten().flatten() {
            let rel = rel.join(e.file_name());
            match std::fs::symlink_metadata(e.path()) {
                Ok(m) if m.is_dir() => stack.push(rel),
                Ok(m) => out.push((rel, m.len())),
                Err(_) => {}
            }
        }
    }
    out
}

/// After something was moved back from the Trash: each piece is where it was.
pub fn moved_back(moves: &[(PathBuf, PathBuf)]) -> Vec<Check> {
    let back = moves.iter().filter(|(from, _)| std::fs::symlink_metadata(from).is_ok()).count();
    vec![check("moved_back", back == moves.len(), &[("n", moves.len().to_string()), ("got", back.to_string())])]
}

/// One check in English.
pub fn en(c: &Check) -> String {
    let a = |k: &str| c.args.get(k).cloned().unwrap_or_default();
    let (yes, no) = match c.code.as_str() {
        "gone" => ("the folder is gone".into(), "the folder is still there".into()),
        "commit_kept" => (format!("its last commit {} is still in the repo", a("commit")), format!("its last commit {} is NOT in the repo", a("commit"))),
        "branch_kept" => (format!("branch {} still points at it", a("branch")), format!("branch {} no longer points at it", a("branch"))),
        "copied" => (format!("{} git-ignored file(s) are in the copy", a("n")), format!("the copy holds {} of {} git-ignored file(s)", a("have"), a("n"))),
        "files_same" => (
            format!("git sees your files exactly as before ({} changed or untracked, the same ones)", a("n")),
            "git's list of changed files is different after the removal".into(),
        ),
        "back" => ("the worktree is back".into(), "the worktree isn't there".into()),
        "commit_back" => (format!("at the same commit, {}", a("commit")), format!("at commit {}, not {} as it was: the branch moved on since", a("now"), a("commit"))),
        "branch_back" => (format!("on branch {} again", a("branch")), format!("not on branch {} (it is gone or checked out elsewhere)", a("branch"))),
        "files_back" => (format!("all {} git-ignored file(s) are back", a("n")), format!("{} of {} git-ignored file(s) are back as they were", a("got"), a("n"))),
        "moved_back" => (format!("all {} piece(s) are where they were", a("n")), format!("{} of {} piece(s) are where they were", a("got"), a("n"))),
        other => (other.to_string(), format!("{other}: failed")),
    };
    if c.ok { format!("checked: {yes}") } else { format!("NOT as expected: {no}") }
}

/// One thing sparekit removed, with what it checked then and since.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// When it was removed (ISO 8601).
    pub time: String,
    pub via: String,
    /// Free space after minus before, measured on its volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freed_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// It went to the Trash: its space comes back when the Trash is emptied.
    #[serde(default)]
    pub trashed: bool,
    /// What emptying the Trash gives back of it: None when it isn't there any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_trash_bytes: Option<u64>,
    /// Checked right after the removal.
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_at: Option<String>,
    /// Checked right after the restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restored_checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restored_notes: Vec<String>,
    /// Whether restore can bring it back now.
    pub restorable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partly: Option<String>,
}

/// Everything sparekit removed, newest first, with its checks and whether it came back.
pub fn history(cfg: &Config) -> Result<Vec<Receipt>, String> {
    let f = State::new(&cfg.state_dir).dir().join("log.jsonl");
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("couldn't read the log: {e}")),
    };
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let checks = |v: &Value, k: &str| -> Vec<Check> { v.get(k).and_then(|c| serde_json::from_value(c.clone()).ok()).unwrap_or_default() };
    let entries: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let waiting = crate::restore::removed(cfg)?;
    let mut out = Vec::new();
    // Newest first: a name in the Trash can have been used by an older removal too.
    let mut counted = std::collections::HashSet::new();
    for e in entries.iter().rev().filter(|e| s(e, "outcome").as_deref() == Some("removed")) {
        let (Some(id), Some(time)) = (s(e, "id"), s(e, "time")) else { continue };
        let path = s(e, "path").map(PathBuf::from);
        let mut r = Receipt {
            name: s(e, "name")
                .or_else(|| path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| id.clone()),
            kind: s(e, "kind").unwrap_or_else(|| "worktree".into()),
            via: s(e, "via").unwrap_or_default(),
            freed_bytes: e.get("freed_bytes").and_then(Value::as_i64),
            size_bytes: e.get("size_bytes").and_then(Value::as_u64),
            checks: checks(e, "checks"),
            trashed: e.get("moves").and_then(Value::as_array).is_some_and(|m| !m.is_empty()),
            path,
            ..Default::default()
        };
        if let Some(back) = entries.iter().find(|x| {
            s(x, "outcome").as_deref() == Some("restored") && s(x, "id").as_deref() == Some(&id) && s(x, "removed_at").as_deref() == Some(&time)
        }) {
            r.restored_at = s(back, "time");
            r.restored_checks = checks(back, "checks");
            r.restored_notes = back.get("notes").and_then(|n| serde_json::from_value(n.clone()).ok()).unwrap_or_default();
        } else if let Some(w) = waiting.iter().find(|w| w.id == id && w.time == time) {
            let there = |to: &PathBuf| std::fs::symlink_metadata(to).is_ok();
            let new = w.moves.iter().filter(|(_, to)| counted.insert(to.clone())).count();
            if new > 0 && new == w.moves.len() && w.moves.iter().all(|(_, to)| there(to)) {
                r.in_trash_bytes = e.get("frees_bytes").and_then(Value::as_u64).or(r.size_bytes);
            }
            r.restorable = w.restorable;
            r.why_not = w.why_not.clone();
            r.partly = w.partly.clone();
        }
        r.id = id;
        r.time = time;
        out.push(r);
    }
    Ok(out)
}
