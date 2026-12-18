//! Agents sparekit knows only by the program they run as. They keep no list of open
//! conversations sparekit reads, so a worktree of theirs is judged by the recency rule.

use super::Holder;

pub const GEMINI: Holder = Holder { id: "gemini", name: "Gemini CLI", programs: &["gemini"], packages: &["@google/gemini-cli"], ..Holder::NONE };
pub const AIDER: Holder = Holder { id: "aider", name: "Aider", programs: &["aider"], ..Holder::NONE };
pub const OPENCODE: Holder = Holder { id: "opencode", name: "opencode", programs: &["opencode"], ..Holder::NONE };
pub const AMP: Holder = Holder { id: "amp", name: "Amp", programs: &["amp"], packages: &["@sourcegraph/amp"], ..Holder::NONE };
pub const COPILOT: Holder = Holder { id: "copilot", name: "GitHub Copilot CLI", programs: &["copilot"], packages: &["@github/copilot"], ..Holder::NONE };
