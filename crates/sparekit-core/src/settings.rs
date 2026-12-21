//! The rules the developer set: `settings.json` in the state folder. Every threshold
//! sparekit decides by is listed in each scan with its value, its default and whether it
//! was changed, so no decision rests on a number the user can't see or move.
//!
//! Only a person changes them: in this file, or on the page, where a change that offers more
//! is saved only after they say yes in a dialog of the system. The MCP server has no tool that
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
    device_days: Option<u64>,
    tool_days: Option<u64>,
    worktree_build_days: Option<u64>,
    build_stale_days: Option<u64>,
    min_process_hours: Option<u64>,
    session_quiet_hours: Option<u64>,
    model_idle_days: Option<u64>,
    save_limit_mb: Option<u64>,
    min_build_mb: Option<u64>,
    hold_days: Option<u64>,
    dialog_on_x11: Option<bool>,
    #[serde(default)]
    keep: Vec<String>,
    #[serde(default)]
    local_files: Vec<String>,
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    skip: Vec<String>,
    #[serde(default)]
    skip_kinds: Vec<String>,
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
    // A mistyped id would leave on a kind the user meant to turn off.
    if let Some(bad) = f.skip_kinds.iter().find(|k| !kind_known(k, crate::provider::RETIRED)) {
        cfg.settings_error = Some(format!("{}: \"skip_kinds\" names \"{bad}\", which is no kind sparekit has", file.display()));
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
    // One number used to decide for all three. A file that raised it keeps them all raised; one
    // that lowered it, for its worktrees, doesn't lower what deletes a simulator for good.
    let days = |v: Option<u64>, default: u32| match v {
        Some(v) => v.min(u32::MAX as u64) as u32,
        None => default.max(f.recent_days.map_or(0, |r| r.min(u32::MAX as u64) as u32)),
    };
    cfg.device_days = days(f.device_days, cfg.device_days);
    cfg.tool_days = days(f.tool_days, cfg.tool_days);
    if let Some(v) = f.worktree_build_days {
        cfg.worktree_build_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.build_stale_days {
        cfg.build_stale_days = v.min(u32::MAX as u64) as u32;
    }
    // Never less than a day: what was removed a moment ago can still be asked back.
    if let Some(v) = f.hold_days {
        cfg.hold_days = v.clamp(1, u32::MAX as u64) as u32;
    }
    if let Some(v) = f.dialog_on_x11 {
        cfg.dialog_on_x11 = v;
    }
    if let Some(v) = f.model_idle_days {
        cfg.model_idle_days = v.min(u32::MAX as u64) as u32;
    }
    if let Some(v) = f.min_process_hours {
        cfg.min_process_hours = v;
    }
    if let Some(v) = f.session_quiet_hours {
        cfg.session_quiet_hours = v;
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
    cfg.skip_kinds = f.skip_kinds.clone();
    cfg.rules = rules(cfg, &f);
}

/// Thresholds that follow `recent_days` when the file doesn't name them.
const SPLIT: [&str; 2] = ["device_days", "tool_days"];

/// What a threshold may be set to on the page. The file takes any whole number.
pub const RANGE: std::ops::RangeInclusive<u64> = 1..=3650;

/// Each threshold as the file says now, or its default.
pub fn now(state_dir: &Path) -> Result<Vec<Rule>, String> {
    now_on(state_dir, Config::from_env().own_trash_dir)
}

/// The same, on a machine that holds what it removes in `own_trash_dir`, or has a trash (None).
pub(crate) fn now_on(state_dir: &Path, own_trash_dir: Option<PathBuf>) -> Result<Vec<Rule>, String> {
    let mut cfg = Config::isolated(state_dir.to_path_buf());
    cfg.own_trash_dir = own_trash_dir;
    let d = |k: &str| rules(&cfg, &File::default()).iter().find(|r| r.key == k).map(|r| r.default).unwrap_or(0);
    let (device, tool) = (d("device_days"), d("tool_days"));
    let (recent, wt, build, model, hours, quiet, save, min) = (
        d("recent_days"), d("worktree_build_days"), d("build_stale_days"), d("model_idle_days"),
        d("min_process_hours"), d("session_quiet_hours"), d("save_limit_mb"), d("min_build_mb"),
    );
    cfg.recent_days = recent as u32;
    cfg.device_days = device as u32;
    cfg.tool_days = tool as u32;
    cfg.worktree_build_days = wt as u32;
    cfg.build_stale_days = build as u32;
    cfg.model_idle_days = model as u32;
    cfg.min_process_hours = hours;
    cfg.session_quiet_hours = quiet;
    cfg.save_limit_bytes = save * MB;
    cfg.min_build_bytes = min * MB;
    apply(&mut cfg, &crate::config::home());
    match cfg.settings_error {
        Some(e) => Err(e),
        None => Ok(cfg.rules),
    }
}

/// One threshold the user wants to move.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub key: String,
    pub from: u64,
    pub to: u64,
    pub unit: String,
    /// More is offered than with the value it has now.
    pub looser: bool,
}

/// What `wanted` would change, against the file as it is now. A name that is no threshold,
/// or a value out of range, is an error; a value that is already set is left out.
pub fn changes(state_dir: &Path, wanted: &[(String, u64)]) -> Result<Vec<Change>, String> {
    let have = now(state_dir)?;
    let mut out = Vec::new();
    for (key, to) in wanted {
        let r = have.iter().find(|r| &r.key == key).ok_or_else(|| format!("there is no rule \"{key}\""))?;
        if !RANGE.contains(to) {
            return Err(format!("{key} takes {} to {}", RANGE.start(), RANGE.end()));
        }
        if *to != r.value {
            let looser = if key == "save_limit_mb" { *to > r.value } else { *to < r.value };
            out.push(Change { key: key.clone(), from: r.value, to: *to, unit: r.unit.clone(), looser });
        }
    }
    Ok(out)
}

/// Whether `skip_kinds` may name `id`: a kind sparekit has, or one taken out of the code.
fn kind_known(id: &str, retired: &[&str]) -> bool {
    crate::provider::kind(id).is_some() || retired.contains(&id)
}

/// The kinds turned off in the file as it is now.
pub fn kinds_off(state_dir: &Path) -> Result<Vec<String>, String> {
    let mut cfg = Config::isolated(state_dir.to_path_buf());
    apply(&mut cfg, &crate::config::home());
    match cfg.settings_error {
        Some(e) => Err(e),
        None => Ok(cfg.skip_kinds),
    }
}

/// A kind the user wants turned on or off.
#[derive(Clone, Debug, PartialEq)]
pub struct KindChange {
    pub id: String,
    pub on: bool,
}

impl KindChange {
    /// Turning one on offers more; turning one off keeps more.
    pub fn looser(&self) -> bool {
        self.on
    }
}

/// What `wanted` would change, against the file as it is now. An id no kind has is an
/// error; a kind already as wanted is left out.
pub fn kind_changes(state_dir: &Path, wanted: &[(String, bool)]) -> Result<Vec<KindChange>, String> {
    let off = kinds_off(state_dir)?;
    let mut out = Vec::new();
    for (id, on) in wanted {
        if crate::provider::kind(id).is_none() {
            return Err(format!("there is no kind \"{id}\""));
        }
        if off.contains(id) == *on {
            out.push(KindChange { id: id.clone(), on: *on });
        }
    }
    Ok(out)
}

/// Write the changes into the file, keeping everything else in it. Refuses when a value
/// isn't what it was when the change was made. A value that is the default leaves the file.
pub fn save(state_dir: &Path, list: &[Change], via: &str) -> Result<(), String> {
    save_all(state_dir, list, &[], via)
}

/// The same, with kinds turned on and off.
pub fn save_all(state_dir: &Path, list: &[Change], kinds: &[KindChange], via: &str) -> Result<(), String> {
    let have = now(state_dir)?;
    let file = path(state_dir);
    let mut v: serde_json::Map<String, serde_json::Value> = match std::fs::read_to_string(&file) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{} couldn't be read: {e}", file.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(format!("{} couldn't be opened: {e}", file.display())),
    };
    for c in list {
        let r = have.iter().find(|r| r.key == c.key).ok_or_else(|| format!("there is no rule \"{}\"", c.key))?;
        if r.value != c.from {
            return Err(format!("{} changed in the meantime: look at it again", c.key));
        }
        if c.key == "recent_days" {
            // Moving this one alone: the two it used to decide for stay where they are.
            for k in SPLIT {
                let now = have.iter().find(|r| r.key == k).map(|r| r.value).unwrap_or(7);
                v.entry(k).or_insert(now.into());
            }
        }
        if c.to == r.default && !SPLIT.contains(&c.key.as_str()) {
            v.remove(&c.key);
        } else {
            v.insert(c.key.clone(), c.to.into());
        }
    }
    if !kinds.is_empty() {
        let mut off: Vec<String> = v.get("skip_kinds").and_then(|x| serde_json::from_value(x.clone()).ok()).unwrap_or_default();
        for k in kinds {
            // Changed in the meantime: refused, as a threshold is.
            if k.on != off.contains(&k.id) {
                return Err(format!("{} changed in the meantime: look at it again", k.id));
            }
            if k.on {
                off.retain(|x| x != &k.id);
            } else {
                off.push(k.id.clone());
            }
        }
        if off.is_empty() {
            v.remove("skip_kinds");
        } else {
            v.insert("skip_kinds".into(), off.into());
        }
    }
    let state = crate::state::State::new(state_dir);
    let moved: Vec<_> = list.iter().map(|c| serde_json::json!({"key": c.key, "from": c.from, "to": c.to})).collect();
    let mut line = serde_json::json!({"time": crate::util::iso(crate::util::now_secs()), "outcome": "rules-changed", "via": via, "rules": moved});
    if !kinds.is_empty() {
        line["kinds"] = kinds.iter().map(|k| serde_json::json!({"kind": k.id, "on": k.on})).collect();
    }
    // The log first, as with a removal: no change of a rule without its line.
    state.append_log(&line)?;
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    state.write("settings.json", &format!("{text}\n"))
}

/// Every threshold with its default. Lower days and hours offer more; so does a higher copy
/// limit (a worktree with larger ignored files can go) and a lower size floor shows more.
fn rules(cfg: &Config, f: &File) -> Vec<Rule> {
    let rule = |key: &str, value: u64, default: u64, unit: &str, set: bool, lower_is_looser: bool| Rule {
        key: key.into(),
        value,
        default,
        unit: unit.into(),
        changed: value != default && (set || SPLIT.contains(&key)),
        looser: set && if lower_is_looser { value < default } else { value > default },
    };
    let mut all = vec![
        rule("recent_days", cfg.recent_days as u64, 7, "days", f.recent_days.is_some(), true),
        rule("device_days", cfg.device_days as u64, 7, "days", f.device_days.is_some(), true),
        rule("tool_days", cfg.tool_days as u64, 7, "days", f.tool_days.is_some(), true),
        rule("worktree_build_days", cfg.worktree_build_days as u64, 7, "days", f.worktree_build_days.is_some(), true),
        rule("build_stale_days", cfg.build_stale_days as u64, 30, "days", f.build_stale_days.is_some(), true),
        rule("model_idle_days", cfg.model_idle_days as u64, 30, "days", f.model_idle_days.is_some(), true),
        rule("min_process_hours", cfg.min_process_hours, 24, "hours", f.min_process_hours.is_some(), true),
        rule("session_quiet_hours", cfg.session_quiet_hours, 24, "hours", f.session_quiet_hours.is_some(), true),
        rule("save_limit_mb", cfg.save_limit_bytes / MB, 100, "MB", f.save_limit_mb.is_some(), false),
        rule("min_build_mb", cfg.min_build_bytes / MB, 20, "MB", f.min_build_mb.is_some(), true),
    ];
    // Only where sparekit holds what it removes: with a trash, the person empties it.
    if crate::own_trash::bin(cfg).is_some_and(|(_, held)| held) {
        all.push(rule("hold_days", cfg.hold_days as u64, 30, "days", f.hold_days.is_some(), true));
    }
    all
}

/// The path in `keep` that `p` is, is under, or holds. Both ways `p` can be written count:
/// as it is, and with its links followed.
pub fn kept<'a>(cfg: &'a Config, p: &Path) -> Option<&'a PathBuf> {
    if cfg.keep.is_empty() {
        return None;
    }
    let real = crate::util::canon(p);
    cfg.keep.iter().find(|k| [p, &real].iter().any(|p| crate::util::inside(p, k) || crate::util::inside(k, p)))
}

/// The same for everything that goes with an item.
pub fn kept_item<'a>(cfg: &'a Config, it: &crate::model::Resource) -> Option<&'a PathBuf> {
    it.path.iter().chain(&it.extra_paths).find_map(|p| kept(cfg, p))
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
        (cfg.recent_days, cfg.device_days, cfg.tool_days) = (7, 7, 7);
        std::fs::write(path(t.path()), text).unwrap();
        apply(&mut cfg, Path::new("/home/x"));
        cfg
    }

    #[test]
    fn no_file_is_the_defaults_and_nothing_is_changed() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = Config::isolated(t.path().to_path_buf());
        (cfg.recent_days, cfg.device_days, cfg.tool_days) = (7, 7, 7);
        cfg.model_idle_days = 30;
        apply(&mut cfg, Path::new("/home/x"));
        assert!(cfg.settings_error.is_none());
        assert_eq!(cfg.rules.len(), 10);
        assert!(cfg.rules.iter().all(|r| !r.changed && !r.looser && r.value == r.default), "{:?}", cfg.rules);
    }

    #[test]
    // Unix only: its paths are written the Unix way.
    #[cfg(unix)]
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

    /// One number used to decide for worktrees, devices and tools together.
    #[test]
    fn the_split_thresholds_never_get_looser_by_themselves() {
        let d = |text: &str| {
            let c = with(text);
            (c.recent_days, c.device_days, c.tool_days)
        };
        assert_eq!(d("{}"), (7, 7, 7));
        assert_eq!(d(r#"{"recent_days": 30}"#), (30, 30, 30));
        assert_eq!(d(r#"{"recent_days": 2}"#), (2, 7, 7));
        assert_eq!(d(r#"{"recent_days": 30, "device_days": 3}"#), (30, 3, 30));
        // Changing one of them on the page leaves the others where they were.
        let t = tempfile::tempdir().unwrap();
        std::fs::write(path(t.path()), r#"{"recent_days": 30}"#).unwrap();
        let one = |k: &str, v: u64| save(t.path(), &changes(t.path(), &[(k.to_string(), v)]).unwrap(), "test").unwrap();
        one("recent_days", 2);
        let read = || {
            let mut c = Config::isolated(t.path().to_path_buf());
            (c.recent_days, c.device_days, c.tool_days) = (7, 7, 7);
            apply(&mut c, Path::new("/home/x"));
            assert!(c.settings_error.is_none(), "{:?}", c.settings_error);
            (c.recent_days, c.device_days, c.tool_days)
        };
        assert_eq!(read(), (2, 30, 30));
        one("tool_days", 7);
        one("recent_days", 60);
        assert_eq!(read(), (60, 30, 7), "back to the default, and it stays there");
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
    fn the_dialog_on_x11_is_on_until_the_file_turns_it_off() {
        assert!(with("{}").dialog_on_x11);
        assert!(!with(r#"{"dialog_on_x11": false}"#).dialog_on_x11);
        assert!(with(r#"{"dialog_on_x11": "no"}"#).settings_error.is_some());
    }

    /// How long a removed thing is held is a rule only where sparekit holds it; fewer days
    /// delete sooner, so that is the change a person is asked about.
    #[test]
    fn the_days_a_removed_thing_is_held_are_a_rule_only_where_it_is_held() {
        let t = tempfile::tempdir().unwrap();
        let key = |held: Option<PathBuf>| now_on(t.path(), held).unwrap().into_iter().find(|r| r.key == "hold_days");
        assert_eq!(key(None), None);
        let r = key(Some(t.path().join("held"))).unwrap();
        assert_eq!((r.value, r.default, r.unit.as_str(), r.changed), (30, 30, "days", false));
        std::fs::write(path(t.path()), r#"{"hold_days": 0}"#).unwrap();
        let r = key(Some(t.path().join("held"))).unwrap();
        assert_eq!((r.value, r.changed, r.looser), (1, true, true), "never under a day");
    }

    #[test]
    // Unix only: its paths are written the Unix way.
    #[cfg(unix)]
    fn a_change_from_the_page_keeps_the_rest_of_the_file_and_is_logged() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(path(t.path()), r#"{"recent_days": 10, "keep": ["/work/atlas"]}"#).unwrap();
        let want = |k: &str, v: u64| changes(t.path(), &[(k.to_string(), v)]);
        // Against what it is now, not against the default: 8 is stricter than 7 but looser than 10.
        assert!(want("recent_days", 8).unwrap()[0].looser);
        assert!(!want("recent_days", 12).unwrap()[0].looser);
        assert!(want("save_limit_mb", 200).unwrap()[0].looser && !want("save_limit_mb", 50).unwrap()[0].looser);
        assert!(want("recent_days", 10).unwrap().is_empty());
        for (k, v) in [("recent_days", 0), ("recent_days", 99_999), ("keep", 1), ("nothing", 5)] {
            assert!(want(k, v).is_err(), "{k} {v}");
        }
        let stale = want("recent_days", 12).unwrap();
        save(t.path(), &want("model_idle_days", 60).unwrap(), "page").unwrap();
        save(t.path(), &want("recent_days", 7).unwrap(), "page").unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path(t.path())).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({"keep": ["/work/atlas"], "model_idle_days": 60, "device_days": 10, "tool_days": 10}));
        assert!(save(t.path(), &stale, "page").unwrap_err().contains("meantime"));
        let log = std::fs::read_to_string(t.path().join("log.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 2);
        // A file that can't be read is never written over.
        std::fs::write(path(t.path()), "{").unwrap();
        assert!(want("recent_days", 12).is_err() && save(t.path(), &stale, "page").is_err());
        assert_eq!(std::fs::read_to_string(path(t.path())).unwrap(), "{");
    }

    #[test]
    fn an_id_no_kind_has_stops_every_removal() {
        let cfg = with(r#"{"skip_kinds": ["ios-backup", "no-such-kind"]}"#);
        assert!(cfg.settings_error.as_deref().is_some_and(|e| e.contains("no-such-kind")), "{:?}", cfg.settings_error);
        assert!(cfg.skip_kinds.is_empty(), "a file that can't be read changes nothing");
        let cfg = with(r#"{"skip_kinds": ["ios-backup"]}"#);
        assert_eq!((cfg.settings_error, cfg.skip_kinds), (None, vec!["ios-backup".to_string()]));
    }

    #[test]
    fn a_retired_id_is_valid() {
        assert!(kind_known("gone-kind", &["gone-kind"]));
        assert!(!kind_known("gone-kind", &[]));
        assert!(kind_known("build-dir", &[]));
    }

    #[test]
    fn patterns() {
        assert!(matches("*.sqlite", "Local.SQLite") && matches("notes.*", "notes.md") && matches("*secret*", "my-secret.txt"));
        assert!(matches("a*b*c", "aXbYc") && matches("plain", "PLAIN"));
        assert!(!matches("*.sqlite", "sqlite") && !matches("plain", "plainer") && !matches("a*b*c", "acb"));
    }
}
