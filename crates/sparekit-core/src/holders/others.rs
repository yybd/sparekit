//! Agents sparekit knows only by the program they run as. They keep no list of open
//! conversations sparekit reads, so a worktree of theirs is judged by the recency rule.

use super::Holder;

/// Program: Gemini CLI, told by its program `gemini` and its npm package `@google/gemini-cli`.
/// Records: none.
/// Not read: none.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs every_agent_has_an_id_of_its_own_and_a_name,
///   no_two_agents_claim_the_same_name;
///   src/holders/shown.rs agents_are_known_by_program_and_by_script;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const GEMINI: Holder = Holder { id: "gemini", name: "Gemini CLI", programs: &["gemini"], packages: &["@google/gemini-cli"], ..Holder::NONE };
/// Program: Aider, told by its program `aider`, also as the script `python` runs.
/// Records: none.
/// Not read: none.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs every_agent_has_an_id_of_its_own_and_a_name,
///   no_two_agents_claim_the_same_name;
///   src/holders/shown.rs agents_are_known_by_program_and_by_script;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const AIDER: Holder = Holder { id: "aider", name: "Aider", programs: &["aider"], ..Holder::NONE };
/// Program: opencode, told by its program `opencode`.
/// Records: none.
/// Not read: none.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs every_agent_has_an_id_of_its_own_and_a_name,
///   no_two_agents_claim_the_same_name;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const OPENCODE: Holder = Holder { id: "opencode", name: "opencode", programs: &["opencode"], ..Holder::NONE };
/// Program: Amp, told by its program `amp` and its npm package `@sourcegraph/amp`.
/// Records: none.
/// Not read: none.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs every_agent_has_an_id_of_its_own_and_a_name,
///   no_two_agents_claim_the_same_name;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const AMP: Holder = Holder { id: "amp", name: "Amp", programs: &["amp"], packages: &["@sourcegraph/amp"], ..Holder::NONE };
/// Program: GitHub Copilot CLI, told by its program `copilot` and its npm package
///   `@github/copilot`.
/// Records: none.
/// Not read: none.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs every_agent_has_an_id_of_its_own_and_a_name,
///   no_two_agents_claim_the_same_name;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const COPILOT: Holder = Holder { id: "copilot", name: "GitHub Copilot CLI", programs: &["copilot"], packages: &["@github/copilot"], ..Holder::NONE };
