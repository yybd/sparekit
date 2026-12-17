//! Shared state: the last scan, the removal log and the lock.

use crate::model::ScanReport;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The version of a line of `log.jsonl`. A line without one is from before lines had it, and
/// reads as this version does. `restore` reads lines of any age, so the number goes up only
/// when an older reader would get a newer line wrong.
pub const LOG_VERSION: u64 = 1;

pub struct State {
    dir: PathBuf,
}

/// Held while removing. Released when dropped.
pub struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // Unlock explicitly: closing isn't enough when a child process forked in the
        // meantime still holds a copy of the descriptor until it execs.
        let _ = self.0.unlock();
    }
}

impl State {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The folder is this user's alone: the scan names their projects and sessions, and
    /// `saved/` holds copies of files like `.env`. One made before this rule is closed too.
    fn ensure(&self) -> Result<(), String> {
        fs::create_dir_all(&self.dir)
            .map_err(|e| format!("can't create {}: {e}", self.dir.display()))?;
        only_mine(&self.dir, 0o700);
        for name in ["last-scan.json", "log.jsonl", "lock", "settings.json", "page.json"] {
            only_mine(&self.dir.join(name), 0o600);
        }
        Ok(())
    }

    pub fn save_scan(&self, r: &ScanReport) -> Result<(), String> {
        self.write("last-scan.json", &serde_json::to_string_pretty(r).map_err(|e| e.to_string())?)
    }

    /// Replace a file in the state folder in one step, so nobody reads half of it.
    pub(crate) fn write(&self, name: &str, text: &str) -> Result<(), String> {
        self.ensure()?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        let dst = self.dir.join(name);
        // Made closed, rather than closed after it was written.
        let _ = fs::remove_file(&tmp);
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &dst).map_err(|e| format!("can't write {}: {e}", dst.display()))
    }

    pub fn load_scan(&self) -> Result<ScanReport, String> {
        let f = self.dir.join("last-scan.json");
        let text = fs::read_to_string(&f)
            .map_err(|_| "No scan yet. Run a scan first.".to_string())?;
        let version = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.get("version")?.as_u64());
        if version.is_some_and(|v| v != crate::model::REPORT_VERSION as u64) {
            return Err("The last scan was made by another version of sparekit. Run a scan again.".into());
        }
        serde_json::from_str(&text)
            .map_err(|e| format!("The last scan can't be read ({e}). Run a scan again."))
    }

    /// The last scan, to remove or stop by: only one of this computer.
    pub fn scan_to_act_on(&self) -> Result<ScanReport, String> {
        let scan = self.load_scan()?;
        match (&scan.machine, crate::util::machine()) {
            (Some(theirs), Some(ours)) if *theirs == ours => Ok(scan),
            (Some(_), Some(_)) => Err("The last scan was made on another computer. Run a scan here first.".into()),
            _ => Err("sparekit couldn't tell which computer the last scan is of. Run a scan again.".into()),
        }
    }

    /// Every line of the log. A log that is there and can't be read is an error, not an
    /// empty log: what was removed is in it. So is one with lines of a newer sparekit, whose
    /// meaning this one doesn't know.
    pub fn read_log(&self) -> Result<Vec<serde_json::Value>, String> {
        let f = self.dir.join("log.jsonl");
        let text = match fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(format!("couldn't read the log of what was removed ({}): {e}", f.display())),
        };
        let lines: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        if lines.iter().any(|l| l.get("v").and_then(|v| v.as_u64()).is_some_and(|v| v > LOG_VERSION)) {
            return Err("The log of what was removed has lines written by a newer sparekit. Use that version to restore.".into());
        }
        Ok(lines)
    }

    pub fn append_log(&self, entry: &serde_json::Value) -> Result<(), String> {
        self.ensure()?;
        let mut entry = entry.clone();
        if let Some(o) = entry.as_object_mut() {
            o.insert("v".into(), LOG_VERSION.into());
        }
        let f = self.dir.join("log.jsonl");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&f)
            .map_err(|e| format!("can't open {}: {e}", f.display()))?;
        writeln!(file, "{entry}").map_err(|e| format!("can't write {}: {e}", f.display()))?;
        // On the disk before anything is removed on its word.
        file.sync_data().map_err(|e| format!("can't write {}: {e}", f.display()))
    }

    /// One removal at a time, across the CLI, the MCP server and anything else.
    pub fn try_lock(&self) -> Result<Lock, String> {
        self.ensure()?;
        let f = self.dir.join("lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&f)
            .map_err(|e| format!("can't open {}: {e}", f.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(fs::TryLockError::WouldBlock) => {
                Err("Another sparekit removal is running. Try again when it ends.".into())
            }
            Err(fs::TryLockError::Error(e)) => Err(format!("can't lock {}: {e}", f.display())),
        }
    }
}

/// Take away everyone else's access, and never add any. Links aren't followed.
fn only_mine(p: &Path, mode: u32) {
    let Ok(m) = fs::symlink_metadata(p) else { return };
    let now = m.permissions().mode() & 0o777;
    if !m.is_symlink() && now & !mode != 0 {
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(now & mode));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_else_can_read_the_state_folder() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("state");
        fs::create_dir(&dir).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // As an older version left it.
        for f in ["last-scan.json", "log.jsonl"] {
            fs::write(dir.join(f), "{}\n").unwrap();
            fs::set_permissions(dir.join(f), fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let s = State::new(&dir);
        s.write("settings.json", "{}").unwrap();
        drop(s.try_lock().unwrap());
        s.append_log(&serde_json::json!({"a": 1})).unwrap();
        assert_eq!(mode(&dir), 0o700);
        for f in ["last-scan.json", "log.jsonl", "settings.json", "lock"] {
            assert_eq!(mode(&dir.join(f)), 0o600, "{f}");
        }
        assert_eq!(fs::read_to_string(dir.join("log.jsonl")).unwrap(), "{}\n{\"a\":1,\"v\":1}\n");
        assert_eq!(s.read_log().unwrap().len(), 2);
        s.append_log(&serde_json::json!({"a": 2})).unwrap();
        let newer = fs::read_to_string(dir.join("log.jsonl")).unwrap().replace("{\"a\":2,\"v\":1}", "{\"a\":2,\"v\":99}");
        fs::write(dir.join("log.jsonl"), newer).unwrap();
        assert!(s.read_log().unwrap_err().contains("newer sparekit"));
    }
}
