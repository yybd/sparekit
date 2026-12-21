//! Removal by a policy approved beforehand, for a machine no one sits at. The design, and
//! the owner's approval of it, are in docs/policy.md.
//!
//! **A policy only narrows.** A resource goes by it only when the scan alone would offer
//! it to a person, and the policy allows its kind, its place and its age, and its kind is
//! one that comes back by itself. The file counts only when root owns it and no one else
//! can write it: writing it takes the administrator's password, and an agent running as the
//! user can't change it.

use crate::config::Config;
use crate::model::Resource;
use crate::util::{now_secs, parse_iso};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The only kinds a policy may name: each comes back by itself.
pub const KINDS: &[&str] = &["build-dir", crate::worktree_builds::KIND, "cache", "xcode-derived"];

/// Whose file a policy has to be: the administrator's.
pub const ADMIN: u32 = crate::platform::ADMIN;

/// The file, as written.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    v: u32,
    kinds: Vec<String>,
    roots: Vec<PathBuf>,
    older_than_days: u32,
    max_per_run_gb: f64,
    until: String,
}

/// A policy that counts.
#[derive(Clone, Debug, Serialize)]
pub struct Policy {
    pub kinds: Vec<String>,
    pub roots: Vec<PathBuf>,
    pub older_than_days: u32,
    pub max_bytes: u64,
    /// The end of its last day, unix seconds.
    pub until: u64,
    /// Of the file's bytes: each removal it allowed names it in the log.
    pub hash: String,
}

pub fn path(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("policy.json")
}

/// The policy at `path`, if it counts: a plain file, one link, owned by `owner` and
/// writable by no one else, that reads in full and asks only what a policy may.
pub fn read(path: &Path, owner: u32, now: u64) -> Result<Policy, String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("there is no policy at {}", path.display()),
        _ => format!("{} can't be read: {e}", path.display()),
    })?;
    if !m.file_type().is_file() {
        return Err(format!("{} isn't a plain file (a link doesn't count)", path.display()));
    }
    let at = crate::platform::meta(&m);
    if at.links != 1 {
        return Err(format!("{} has more than one name", path.display()));
    }
    if at.owner != owner {
        let who = if owner == 0 { "root" } else { "the owner sparekit expects" };
        return Err(format!(
            "{} isn't owned by {who}, so no one's approval shows: install it with sudo (owner root, mode 644)",
            path.display()
        ));
    }
    if at.others_write {
        return Err(format!("{} can be written by others than its owner: make it mode 644", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{} can't be read: {e}", path.display()))?;
    let f: File = serde_json::from_slice(&bytes).map_err(|e| format!("{} isn't a policy sparekit reads: {e}", path.display()))?;
    if f.v != 1 {
        return Err(format!("policy version {} isn't one sparekit reads", f.v));
    }
    if f.kinds.is_empty() {
        return Err("the policy names no kind".into());
    }
    if let Some(k) = f.kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
        return Err(format!("a policy can't remove {k}: only {}", KINDS.join(", ")));
    }
    if f.roots.is_empty() {
        return Err("the policy names no folder to remove under".into());
    }
    if let Some(r) = f.roots.iter().find(|r| !r.is_absolute()) {
        return Err(format!("{} isn't a whole path", r.display()));
    }
    if !(f.max_per_run_gb > 0.0 && f.max_per_run_gb.is_finite()) {
        return Err("max_per_run_gb has to be more than 0".into());
    }
    let until = (f.until.len() == 10)
        .then(|| parse_iso(&format!("{}T23:59:59Z", f.until)))
        .flatten()
        .ok_or_else(|| format!("until has to be a date, YYYY-MM-DD: {}", f.until))?;
    if until < now {
        return Err(format!("the policy ended on {}: a person renews it", f.until));
    }
    if until > now + 366 * 86_400 {
        return Err("until is more than a year ahead".into());
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in &bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Ok(Policy {
        kinds: f.kinds,
        roots: f.roots.iter().map(|r| crate::util::canon(r)).collect(),
        older_than_days: f.older_than_days,
        max_bytes: (f.max_per_run_gb * 1e9) as u64,
        until,
        hash: format!("{h:016x}"),
    })
}

/// What a run did, or would do.
#[derive(Clone, Debug, Serialize)]
pub struct Run {
    pub policy: Policy,
    pub dry_run: bool,
    /// Removed, or what would be.
    pub removed: Vec<crate::remove::ItemResult>,
    /// Allowed by the policy and offered by the scan, left because the cap was reached.
    pub over_cap: Vec<String>,
    /// Allowed and offered, and left: what it frees wasn't measured, so the cap can't be kept.
    pub unmeasured: Vec<String>,
    /// Allowed by the policy, and refused at the look again right before.
    pub refused: Vec<crate::remove::ItemResult>,
    pub freed_bytes: i64,
}

/// What the scan offers that the policy allows, oldest first.
pub fn chosen<'a>(p: &Policy, offered: impl Iterator<Item = &'a Resource>, now: u64) -> Vec<&'a Resource> {
    let old = now.saturating_sub(p.older_than_days as u64 * 86_400);
    let mut v: Vec<&Resource> = offered
        .filter(|i| i.removable && p.kinds.contains(&i.kind))
        .filter(|i| i.path.as_deref().is_some_and(|d| p.roots.iter().any(|r| crate::util::inside(&crate::util::canon(d), r))))
        // Not known to be old is not old.
        .filter(|i| i.last_used.is_some_and(|t| t <= old))
        .collect();
    v.sort_by_key(|i| (i.last_used, i.id.clone()));
    v
}

/// Run the policy at `path`, owned by `owner` (root, outside tests): scan its folders, and
/// remove what the scan offers and it allows, until the cap.
pub fn run(cfg: &Config, path: &Path, owner: u32, dry_run: bool) -> Result<Run, String> {
    cfg.can_change()?;
    let now = now_secs();
    let p = read(path, owner, now)?;
    // What waited its days in the holding folder goes, also in a run that removes nothing.
    if !dry_run {
        crate::own_trash::expire(cfg);
    }
    // What the user's settings leave out of a scan, a run leaves out too.
    let mut look = Config { measure_size: true, ..cfg.clone() };
    // Never less than the user's own rules.
    look.at_least_days(p.older_than_days);
    let report = crate::scan::scan(&look, &p.roots)?;
    let via = format!("policy:{}", p.hash);
    let mut out = Run { policy: p.clone(), dry_run, removed: vec![], over_cap: vec![], unmeasured: vec![], refused: vec![], freed_bytes: 0 };
    let mut taken: u64 = 0;
    // A kind turned off isn't listed; and were it, a policy never acts on one.
    for it in chosen(&p, report.items.iter().filter(|i| !look.off(&i.kind)), now) {
        let size = match fits(it.frees_bytes.or(it.size_bytes), taken, p.max_bytes) {
            Fits::Yes(size) => size,
            Fits::Unmeasured => {
                out.unmeasured.push(it.id.clone());
                continue;
            }
            Fits::OverCap => {
                out.over_cap.push(it.id.clone());
                continue;
            }
        };
        let mut r = crate::remove::remove(&look, std::slice::from_ref(&it.id), dry_run, &via)?;
        let r = r.results.remove(0);
        if r.outcome == "removed" || r.outcome == "would-remove" {
            taken += size;
            out.freed_bytes += r.freed_bytes.unwrap_or(0);
            out.removed.push(r);
        } else {
            out.refused.push(r);
        }
    }
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
enum Fits {
    Yes(u64),
    OverCap,
    /// A size not known is not a size of nothing.
    Unmeasured,
}

/// Whether one more of `size` stays within the cap, `taken` already gone.
fn fits(size: Option<u64>, taken: u64, max: u64) -> Fits {
    match size {
        None => Fits::Unmeasured,
        Some(s) if taken + s > max => Fits::OverCap,
        Some(s) => Fits::Yes(s),
    }
}

// Unix only until stage 9 opens its step on Windows: the scenes are built with Unix file
// modes and links.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_policy_leaves_a_resource_of_unknown_size() {
        assert_eq!(fits(None, 0, u64::MAX), Fits::Unmeasured);
        assert_eq!(fits(Some(5), 0, 10), Fits::Yes(5));
        assert_eq!(fits(Some(5), 6, 10), Fits::OverCap);
    }

    #[test]
    fn a_policy_refuses_agent_temp() {
        let t = tempfile::tempdir().unwrap();
        let p = write(t.path(), &GOOD.replace(r#""cache""#, r#""agent-temp""#), 0o644);
        assert!(read(&p, me(), NOW).unwrap_err().contains("can't remove agent-temp"));
    }

    fn me() -> u32 {
        crate::platform::uid()
    }
    const NOW: u64 = 1_800_000_000; // 2027-01-15

    fn write(dir: &Path, body: &str, mode: u32) -> PathBuf {
        let p = dir.join("policy.json");
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        p
    }
    const GOOD: &str = r#"{"v":1,"kinds":["build-dir","cache"],"roots":["/w"],"older_than_days":14,"max_per_run_gb":5,"until":"2027-06-30"}"#;

    #[test]
    fn a_policy_counts_only_as_its_owners_file_that_no_one_else_writes() {
        let t = tempfile::tempdir().unwrap();
        let p = write(t.path(), GOOD, 0o644);
        let ok = read(&p, me(), NOW).unwrap();
        assert_eq!((ok.kinds.len(), ok.older_than_days, ok.max_bytes), (2, 14, 5_000_000_000));
        // Root owns it outside tests: a file of the user's shows no one's approval.
        assert!(read(&p, 0, NOW).unwrap_err().contains("owned by root"));
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o664)).unwrap();
        assert!(read(&p, me(), NOW).unwrap_err().contains("written by others"));
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        let link = t.path().join("link.json");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        assert!(read(&link, me(), NOW).unwrap_err().contains("plain file"));
        let other = t.path().join("other.json");
        std::fs::hard_link(&p, &other).unwrap();
        assert!(read(&p, me(), NOW).unwrap_err().contains("more than one name"));
    }

    #[test]
    fn a_policy_can_ask_only_what_comes_back_and_only_for_a_while() {
        let t = tempfile::tempdir().unwrap();
        let bad = |body: &str| read(&write(t.path(), body, 0o644), me(), NOW).unwrap_err();
        assert!(bad(&GOOD.replace("\"cache\"", "\"worktree\"")).contains("can't remove worktree"));
        assert!(bad(&GOOD.replace("\"cache\"", "\"ai-model\"")).contains("can't remove ai-model"));
        assert!(bad(&GOOD.replace("[\"/w\"]", "[]")).contains("no folder"));
        assert!(bad(&GOOD.replace("[\"/w\"]", "[\"w\"]")).contains("whole path"));
        assert!(bad(&GOOD.replace("2027-06-30", "2026-12-01")).contains("ended"));
        assert!(bad(&GOOD.replace("2027-06-30", "2028-06-30")).contains("more than a year"));
        assert!(bad(&GOOD.replace("\"max_per_run_gb\":5", "\"max_per_run_gb\":0")).contains("more than 0"));
        // A key sparekit doesn't know may ask for something it doesn't do.
        assert!(bad(&GOOD.replace("\"v\":1,", "\"v\":1,\"force\":true,")).contains("isn't a policy"));
        assert!(bad("not json").contains("isn't a policy"));
    }

    #[test]
    fn it_chooses_only_what_the_scan_offers_of_its_kinds_places_and_age() {
        let t = tempfile::tempdir().unwrap();
        let root = crate::util::canon(t.path());
        let p = Policy {
            kinds: vec!["build-dir".into()],
            roots: vec![root.join("w")],
            older_than_days: 14,
            max_bytes: 1,
            until: NOW,
            hash: String::new(),
        };
        let r = |id: &str, kind: &str, place: &str, age_days: Option<u64>, removable: bool| Resource {
            id: id.into(),
            kind: kind.into(),
            path: Some(root.join(place)),
            last_used: age_days.map(|d| NOW - d * 86_400),
            removable,
            ..Default::default()
        };
        let all = [
            r("old", "build-dir", "w/a/target", Some(30), true),
            r("older", "build-dir", "w/b/target", Some(60), true),
            r("new", "build-dir", "w/c/target", Some(3), true),
            r("unknown-age", "build-dir", "w/d/target", None, true),
            r("kept", "build-dir", "w/e/target", Some(60), false),
            r("elsewhere", "build-dir", "x/target", Some(60), true),
            r("other-kind", "cache", "w/cache", Some(60), true),
        ];
        let ids: Vec<&str> = chosen(&p, all.iter(), NOW).iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["older", "old"]);
    }
}
