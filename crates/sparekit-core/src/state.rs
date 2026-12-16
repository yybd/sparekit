//! Shared state: the last scan, the removal log and the lock.

use crate::model::ScanReport;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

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

    fn ensure(&self) -> Result<(), String> {
        fs::create_dir_all(&self.dir)
            .map_err(|e| format!("can't create {}: {e}", self.dir.display()))
    }

    pub fn save_scan(&self, r: &ScanReport) -> Result<(), String> {
        self.write("last-scan.json", &serde_json::to_string_pretty(r).map_err(|e| e.to_string())?)
    }

    /// Replace a file in the state folder in one step, so nobody reads half of it.
    pub(crate) fn write(&self, name: &str, text: &str) -> Result<(), String> {
        self.ensure()?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        let dst = self.dir.join(name);
        fs::write(&tmp, text).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &dst).map_err(|e| format!("can't write {}: {e}", dst.display()))
    }

    pub fn load_scan(&self) -> Result<ScanReport, String> {
        let f = self.dir.join("last-scan.json");
        let text = fs::read_to_string(&f)
            .map_err(|_| "No scan yet. Run a scan first.".to_string())?;
        serde_json::from_str(&text)
            .map_err(|e| format!("The last scan can't be read ({e}). Run a scan again."))
    }

    pub fn append_log(&self, entry: &serde_json::Value) -> Result<(), String> {
        self.ensure()?;
        let f = self.dir.join("log.jsonl");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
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
