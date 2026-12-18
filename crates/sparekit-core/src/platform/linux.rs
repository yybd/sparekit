//! Linux: only what the code already answered before there was a Linux build. The rest of
//! the questions in `mod.rs` aren't answered yet, and the compiler lists them
//! (docs/linux.md).

use std::path::{Path, PathBuf};

/// Linux has no one call that answers for a whole folder: it is read one file at a time.
pub fn list_in_full(_: &Path, _: bool) -> Option<Vec<crate::list::Entry>> {
    None
}

/// Not asked yet: a clone's shared blocks are then counted as freed by no one.
pub fn private_bytes(_: &Path) -> Option<u64> {
    None
}

pub fn memory_now() -> Option<crate::memory::Memory> {
    None
}

pub fn state_dir(home: &Path) -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/state")).join("sparekit")
}
