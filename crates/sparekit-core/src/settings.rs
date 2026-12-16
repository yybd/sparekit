//! The rules the developer set: `settings.json` in the state folder. Every threshold
//! sparekit decides by is listed in each scan with its value, its default and whether it
//! was changed, so no decision rests on a number the user can't see or move.
//!
//! Only a person changes them, in this file or in the app. The MCP server has no tool that
//! writes it, and no command-line flag lowers a threshold below what the file says: an
//! agent that could lower a rule and then ask for the removal would be confirming for the
//! user. A file that is there and can't be read stops every removal: its rules may have
//! been stricter than the defaults.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One rule as the scan used it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub key: String,
    pub value: u64,
    pub default: u64,
    /// days, hours or MB.
    pub unit: String,
    pub changed: bool,
    /// The change lets more be offered for removal than the default does.
    pub looser: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct File {
    recent_days: Option<u64>,
    worktree_build_days: Option<u64>,
    build_stale_days: Option<u64>,
    min_process_hours: Option<u64>,
    model_idle_days: Option<u64>,
    save_limit_mb: Option<u64>,
    min_build_mb: Option<u64>,
    #[serde(default)]
    keep: Vec<String>,
    #[serde(default)]
    local_files: Vec<String>,
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    skip: Vec<String>,
}

const MB: u64 = 1024 * 1024;
pub const SKIPS: &[&str] = &["devices", "caches", "ai", "processes"];

pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join("settings.json")
}

fn expand(home: &Path, p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(p),
    }
}

/// Read the settings into `cfg`. No file is the defaults. On an error the defaults stay and
/// `cfg.settings_error` says why; `remove` then refuses.
pub fn apply(cfg: &mut Config, home: &Path) {
    let file = path(&cfg.state_dir);
    let f = match std::fs::read_to_string(&file) {
        Ok(text) => match serde_json::from_str::<File>(&text) {
            Ok(f) => f,
            Err(e) => {
                cfg.settings_error = Some(format!("{} couldn't be read: {e}", file.display()));
                File::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => File::default(),
        Err(e) => {
            cfg.settings_error = Some(format!("{} couldn't be opened: {e}", file.display()));
            File::default()
        }
    };
    if let Some(bad) = f.skip.iter().find(|s| !SKIPS.contains(&s.as_str())) {
        cfg.settings_error = Some(format!("{}: \"skip\" has no \"{bad}\" (it takes {})", file.display(), SKIPS.join(", ")));
    }
    if let Some(bad) = f.keep.iter().chain(&f.roots).find(|p| !expand(home, p).is_absolute()) {
        cfg.settings_error = Some(format!("{}: \"{bad}\" isn't a full path (start it with / or ~/)", file.display()));
    }
    if cfg.settings_error.is_some() {
        cfg.rules = rules(cfg, &File::default());
        return;
    }
    if let Some(v) = f.recent_days {
        cfg.recent_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.worktree_build_days {
        cfg.worktree_build_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.build_stale_days {
        cfg.build_stale_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.model_idle_days {
        cfg.model_idle_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.min_process_hours {
        cfg.min_process_hours = v;
    }
    if let Some(v) = f.save_limit_mb {
        cfg.save_limit_bytes = v.saturating_mul(MB);
    }
    if let Some(v) = f.min_build_mb {
        cfg.min_build_bytes = v.saturating_mul(MB);
    }
    cfg.keep = f.keep.iter().map(|p| crate::util::canon(&expand(home, p))).collect();
    cfg.local_files = f.local_files.clone();
    cfg.roots = f.roots.iter().map(|p| expand(home, p)).collect();
    for s in &f.skip {
        match s.as_str() {
            "devices" => cfg.devices = false,
            "caches" => cfg.caches = false,
            "ai" => cfg.ai = false,
            _ => cfg.processes = false,
        }
    }
    cfg.skipped = f.skip.clone();
    cfg.rules = rules(cfg, &f);
}

/// Every threshold with its default. Lower days and hours offer more; so does a higher copy
/// limit (a worktree with larger ignored files can go) and a lower size floor shows more.
fn rules(cfg: &Config, f: &File) -> Vec<Rule> {
    let rule = |key: &str, value: u64, default: u64, unit: &str, set: bool, lower_is_looser: bool| Rule {
        key: key.into(),
        value,
        default,
        unit: unit.into(),
        changed: set && value != default,
        looser: set && if lower_is_looser { value < default } else { value > default },
    };
    vec![
        rule("recent_days", cfg.recent_days as u64, 7, "days", f.recent_days.is_some(), true),
        rule("worktree_build_days", cfg.worktree_build_days as u64, 7, "days", f.worktree_build_days.is_some(), true),
        rule("build_stale_days", cfg.build_stale_days as u64, 30, "days", f.build_stale_days.is_some(), true),
        rule("model_idle_days", cfg.model_idle_days as u64, 30, "days", f.model_idle_days.is_some(), true),
        rule("min_process_hours", cfg.min_process_hours, 24, "hours", f.min_process_hours.is_some(), true),
        rule("save_limit_mb", cfg.save_limit_bytes / MB, 100, "MB", f.save_limit_mb.is_some(), false),
        rule("min_build_mb", cfg.min_build_bytes / MB, 20, "MB", f.min_build_mb.is_some(), true),
    ]
}

/// The path in `keep` that `p` is, or is under.
pub fn kept<'a>(cfg: &'a Config, p: &Path) -> Option<&'a PathBuf> {
    cfg.keep.iter().find(|k| p.starts_with(k))
}

/// `*.sqlite`, `notes.*`, `*secret*` or a whole name; case doesn't matter.
pub fn matches(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_lowercase(), name.to_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == n;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !n.starts_with(first) || n.len() < first.len() + last.len() || !n[first.len()..].ends_with(last) {
        return false;
    }
    let mut rest = &n[first.len()..n.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str) -> Config {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::isolated(t.path().to_path_buf());
        cfg.recent_days = 7;
        std::fs::write(path(t.path()), text).unwrap();
        apply(&mut cfg, Path::new("/home/x"));
        cfg
    }

    #[test]
    fn no_file_is_the_defaults_and_nothing_is_changed() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::isolated(t.path().to_path_buf());
        cfg.recent_days = 7;
        cfg.model_idle_days = 30;
        apply(&mut cfg, Path::new("/home/x"));
        assert!(cfg.settings_error.is_none());
        assert_eq!(cfg.rules.len(), 7);
        assert!(cfg.rules.iter().all(|r| !r.changed && !r.looser && r.value == r.default), "{:?}", cfg.rules);
    }

    #[test]
    fn a_change_is_applied_and_named() {
        let cfg = with(r#"{"recent_days": 2, "build_stale_days": 60, "save_limit_mb": 500, "keep": ["~/work/atlas"], "skip": ["ai"]}"#);
        assert_eq!((cfg.recent_days, cfg.build_stale_days, cfg.save_limit_bytes), (2, 60, 500 * MB));
        let r = |k: &str| cfg.rules.iter().find(|r| r.key == k).unwrap().clone();
        assert!(r("recent_days").changed && r("recent_days").looser);
        assert!(r("build_stale_days").changed && !r("build_stale_days").looser, "stricter isn't looser");
        assert!(r("save_limit_mb").looser);
        assert!(!r("min_process_hours").changed);
        assert_eq!(cfg.keep, vec![PathBuf::from("/home/x/work/atlas")]);
        assert!(!cfg.ai && cfg.skipped == ["ai"]);
        assert!(kept(&cfg, Path::new("/home/x/work/atlas/target")).is_some());
        assert!(kept(&cfg, Path::new("/home/x/work/atlas2")).is_none());
    }

    #[test]
    fn a_file_that_cannot_be_understood_is_an_error_and_changes_nothing() {
        for bad in ["{", r#"{"recent_dayz": 1}"#, r#"{"recent_days": -1}"#, r#"{"skip": ["everything"]}"#, r#"{"keep": ["relative/path"]}"#] {
            let cfg = with(bad);
            assert!(cfg.settings_error.is_some(), "{bad}");
            assert_eq!(cfg.recent_days, 7, "{bad}");
            assert!(cfg.keep.is_empty());
        }
    }

    #[test]
    fn patterns() {
        assert!(matches("*.sqlite", "Local.SQLite") && matches("notes.*", "notes.md") && matches("*secret*", "my-secret.txt"));
        assert!(matches("a*b*c", "aXbYc") && matches("plain", "PLAIN"));
        assert!(!matches("*.sqlite", "sqlite") && !matches("plain", "plainer") && !matches("a*b*c", "acb"));
    }
}
