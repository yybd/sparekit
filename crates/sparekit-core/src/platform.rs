//! Everything sparekit asks of the system it runs on, in one place: today that is macOS.
//! Nothing here decides anything. A second system is a second file of the same questions,
//! and what the questions have in common is settled then, not before.

use std::path::Path;
use std::process::Command;

/// A query's rows. Opened read-only, and if that fails (the folder can't take a lock file)
/// as the file stands, without its write-ahead log: only when that log holds nothing. What
/// is in it and not yet in the file may be the one open conversation, so a file read without
/// it is not a list that was read.
pub fn sqlite_rows(db: &Path, sql: &str) -> Option<Vec<serde_json::Value>> {
    let run = |uri: String| -> Option<Vec<serde_json::Value>> {
        let out = Command::new("sqlite3").args(["-readonly", "-json", &uri, sql]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        if text.trim().is_empty() {
            return Some(vec![]);
        }
        serde_json::from_str(&text).ok()
    };
    let p = db.to_string_lossy();
    run(format!("file:{p}?mode=ro")).or_else(|| {
        let waiting = match std::fs::metadata(format!("{p}-wal")) {
            Ok(m) => m.len() > 0,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if waiting { None } else { run(format!("file:{p}?immutable=1")) }
    })
}

