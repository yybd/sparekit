//! Agents sparekit knows only by the program they run as. They keep no list of open
//! conversations sparekit reads, so a worktree of theirs is judged by the recency rule.

use super::Agent;

pub const GEMINI: Agent = Agent { id: "gemini", name: "Gemini CLI", programs: &["gemini"], packages: &["@google/gemini-cli"], ..Agent::NONE };
pub const AIDER: Agent = Agent { id: "aider", name: "Aider", programs: &["aider"], ..Agent::NONE };
pub const OPENCODE: Agent = Agent { id: "opencode", name: "opencode", programs: &["opencode"], ..Agent::NONE };
pub const AMP: Agent = Agent { id: "amp", name: "Amp", programs: &["amp"], packages: &["@sourcegraph/amp"], ..Agent::NONE };
pub const COPILOT: Agent = Agent { id: "copilot", name: "GitHub Copilot CLI", programs: &["copilot"], packages: &["@github/copilot"], ..Agent::NONE };
