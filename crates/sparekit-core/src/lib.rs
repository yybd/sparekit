//! sparekit-core: find, classify and safely remove what a developer machine can spare.
//!
//! It knows git worktrees left behind by coding agents, and simulators, emulators, the
//! runtimes and images they boot from, and VMs (shown, never removed). Every
//! surface (the CLI, the MCP server) goes through [`scan`], [`explain`] and
//! [`remove`], so the safety rules in `docs/design.md` live here and only here.

mod ai;
pub mod ask;
mod checks;
mod caches;
pub mod claims;
mod classify;
mod config;
pub mod contact;
mod discover;
mod evidence;
mod git;
mod hosts;
mod items;
mod list;
mod local_files;
mod platform;
pub mod policy;
mod sqlite;
mod memory;
mod model;
mod procs;
mod provider;
mod records;
mod release_files;
mod remove;
mod restore;
mod saved;
mod agent_temp;
mod holders;
mod interfaces;
mod outcome;
pub mod proof;
mod scan;
pub mod settings;
mod size;
mod state;
mod tools;
pub mod modules;
pub mod own_trash;
pub mod said;
pub mod trash;
mod versions;
pub mod util;
pub mod web;
pub mod words;
mod worktree_builds;
mod worktrees;
#[cfg(test)]
mod contract;

pub use config::Config;
pub use items::{fact_en, kind_en, method_en};
pub use memory::{memory_now, Memory};
pub use model::{AgentSession, Answer, Fact, Hold, Resource, Method, Part, Proc, ScanReport, Source, Totals, Worktree};
pub use procs::{stop, stop_approved, StopResult};
pub use remove::{remove, remove_approved, ItemResult, RemoveReport};
pub use restore::{removed, restore, Removed, RestoreResult};
pub use scan::{explain, frees_en, removal_summary, scan};
pub use state::State;

/// Leave one holder out of everything that follows, or none: for a test that weighs what
/// taking it out of the code would offer.
#[doc(hidden)]
pub fn leave_out_holder(id: Option<&str>) {
    holders::leave_out(id)
}

/// The ids of every holder.
pub fn holder_ids() -> Vec<&'static str> {
    holders::ALL.iter().map(|h| h.id).collect()
}

/// The id of every kind there is, whoever finds it: for a test that checks each has a
/// resource of its own somewhere.
pub fn kind_ids() -> Vec<&'static str> {
    provider::kinds().map(|k| k.id).collect()
}

/// For the tests of the shared cases: the platform's reading of Linux's open files, from a
/// made-up `/proc` at `root`, as the user `uid`. The number of files it read, or why it
/// couldn't read them all.
#[doc(hidden)]
pub fn open_files_under(root: &std::path::Path, uid: u32) -> Result<usize, String> {
    platform::procfs::open_files(root, false, uid).map(|v| v.len())
}
