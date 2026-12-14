//! sparekit-core: find, classify and safely remove what a developer machine can spare.
//!
//! v0 knows one kind of item: git worktrees left behind by coding agents. Every
//! surface (the CLI, the MCP server) goes through [`scan`], [`explain`] and
//! [`remove`], so the safety rules in `docs/design.md` live here and only here.

mod classify;
mod config;
mod discover;
mod git;
mod hosts;
mod model;
mod remove;
mod scan;
mod size;
mod state;
pub mod util;
pub mod web;

pub use config::Config;
pub use model::{Hold, Part, Proc, ScanReport, Totals, Worktree};
pub use remove::{remove, ItemResult, RemoveReport};
pub use scan::{explain, removal_summary, scan};
pub use state::State;
