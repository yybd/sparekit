//! Claims from outside: a tool sparekit doesn't know says "I am using this folder".
//!
//! A private agent, a nightly script or a company's own tool writes a small file into
//! `claims/` in sparekit's state folder, and takes it away when it is done:
//!
//! ```json
//! { "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"], "until": 1767000000 }
//! ```
//!
//! **A claim can only keep things.** Nothing in the file can say a folder is free, so
//! nobody has to be trusted to write one: the worst a wrong claim does is keep something
//! that could have gone. Everything at, under or holding a claimed path stays. A claim file
//! that can't be read may name anything, so while one is there nothing with a place on disk
//! is offered. `until` (unix seconds) is optional: a claim without it holds until its file
//! is removed, and one whose time has passed is ignored.

use crate::config::Config;
use crate::model::Fact;
use crate::util::{canon, tilde};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const VERSION: u32 = 1;

#[derive(Deserialize)]
struct File {
    v: u32,
    by: String,
    paths: Vec<PathBuf>,
    until: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Claims {
    /// Who, and the path as written and with its links followed.
    list: Vec<(String, PathBuf, PathBuf)>,
    /// One for each file that is there and couldn't be read.
    pub unread: Vec<Fact>,
    pub expired: usize,
    pub dir: PathBuf,
}

pub fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("claims")
}

pub fn load(cfg: &Config) -> Claims {
    let dir = dir(cfg);
    let mut out = Claims { dir: dir.clone(), ..Default::default() };
    let rd = match std::fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return out,
        Err(_) => {
            out.unread.push(Fact::new("unread_claim", &[("file", tilde(&dir))]));
            return out;
        }
    };
    let now = crate::util::now_secs();
    let bad = |p: &Path| Fact::new("unread_claim", &[("file", tilde(p))]);
    for e in rd {
        let Ok(e) = e else {
            out.unread.push(bad(&dir));
            continue;
        };
        let p = e.path();
        // Only `*.json` is a claim: a note beside them is not one.
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let file = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<File>(&t).ok());
        // A newer format, no name, or a path that isn't whole: it says something sparekit
        // can't follow, which is a claim that wasn't read.
        let Some(f) = file.filter(|f| f.v == VERSION && !f.by.trim().is_empty() && f.paths.iter().all(|p| p.is_absolute())) else {
            out.unread.push(bad(&p));
            continue;
        };
        if f.until.is_some_and(|u| u <= now) {
            out.expired += 1;
            continue;
        }
        let by: String = f.by.trim().chars().take(60).collect();
        out.list.extend(f.paths.into_iter().map(|p| (by.clone(), canon(&p), p)));
    }
    out.list.sort();
    out
}

impl Claims {
    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// Why `p` stays, if a claim says so: it is claimed, is inside a claimed folder, or
    /// holds one. Or a claim that couldn't be read, which may say any of these.
    pub fn on(&self, p: &Path) -> Option<Fact> {
        let real = canon(p);
        let hit = self.list.iter().find(|(_, a, b)| [a, b].iter().any(|c| [p, &real].iter().any(|p| crate::util::inside(p, c) || crate::util::inside(c, p))));
        hit.map(|(by, _, written)| Fact::new("claimed", &[("by", by.clone()), ("path", tilde(written))])).or_else(|| self.unread.first().cloned())
    }

    /// The same for everything that goes with an item.
    pub fn on_item(&self, it: &crate::model::Resource) -> Option<Fact> {
        it.path.iter().chain(&it.extra_paths).find_map(|p| self.on(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(t: &tempfile::TempDir) -> Config {
        std::fs::create_dir_all(t.path().join("state/claims")).unwrap();
        Config::isolated(t.path().join("state"))
    }

    #[test]
    // Unix only: its paths are written the Unix way.
    #[cfg(unix)]
    fn a_claim_keeps_what_it_names_what_is_inside_it_and_what_holds_it() {
        let t = tempfile::tempdir().unwrap();
        let c = cfg(&t);
        std::fs::write(dir(&c).join("a.json"), r#"{"v":1,"by":"night-job","paths":["/work/repo/tree"]}"#).unwrap();
        std::fs::write(dir(&c).join("README.txt"), "not a claim").unwrap();
        let claims = load(&c);
        assert_eq!((claims.count(), claims.unread.len()), (1, 0));
        for p in ["/work/repo/tree", "/work/repo/tree/target", "/work/repo"] {
            let f = claims.on(Path::new(p)).unwrap_or_else(|| panic!("{p}"));
            assert_eq!((f.code.as_str(), f.args["by"].as_str()), ("claimed", "night-job"));
        }
        assert!(claims.on(Path::new("/work/repo/other")).is_none());
        assert!(claims.on(Path::new("/work/repo/tree-2")).is_none(), "a name that starts the same is another folder");
    }

    #[test]
    // Unix only: its paths are written the Unix way.
    #[cfg(unix)]
    fn a_claim_whose_time_has_passed_is_ignored() {
        let t = tempfile::tempdir().unwrap();
        let c = cfg(&t);
        let now = crate::util::now_secs();
        std::fs::write(dir(&c).join("old.json"), format!(r#"{{"v":1,"by":"x","paths":["/a"],"until":{}}}"#, now - 5)).unwrap();
        std::fs::write(dir(&c).join("new.json"), format!(r#"{{"v":1,"by":"y","paths":["/b"],"until":{}}}"#, now + 500)).unwrap();
        let claims = load(&c);
        assert_eq!((claims.count(), claims.expired), (1, 1));
        assert!(claims.on(Path::new("/a")).is_none() && claims.on(Path::new("/b")).is_some());
    }

    /// Each of these says something sparekit can't follow. None of them can be taken for
    /// "claims nothing".
    #[test]
    fn a_claim_that_cant_be_read_keeps_everything() {
        for text in [
            "{ not json",
            r#"{"v":2,"by":"x","paths":["/a"]}"#,
            r#"{"v":1,"by":"","paths":["/a"]}"#,
            r#"{"v":1,"by":"x","paths":["relative/path"]}"#,
            r#"{"v":1,"by":"x"}"#,
            r#"{"v":1,"by":"x","paths":["/a"],"until":"tomorrow"}"#,
        ] {
            let t = tempfile::tempdir().unwrap();
            let c = cfg(&t);
            std::fs::write(dir(&c).join("c.json"), text).unwrap();
            let claims = load(&c);
            assert_eq!(claims.unread.len(), 1, "{text}");
            assert_eq!(claims.on(Path::new("/anything/at/all")).unwrap().code, "unread_claim", "{text}");
        }
    }

    #[test]
    fn no_claims_folder_is_no_claims() {
        let t = tempfile::tempdir().unwrap();
        let claims = load(&Config::isolated(t.path().join("state")));
        assert!(claims.count() == 0 && claims.unread.is_empty() && claims.on(Path::new("/a")).is_none());
    }
}
