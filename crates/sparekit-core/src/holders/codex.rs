//! Codex: the `codex` command and the Codex app.

use super::{Read, State, Holder, Talk};
use crate::util::canon;
use std::path::Path;

/// Program: Codex, told by its program `codex` and its npm package `@openai/codex`. No app
///   name is listed, so the Codex app is not told by its bundle.
/// Records: its conversations, the `threads` table (cwd, title, updated_at, archived) of the
///   newest `state_<n>.sqlite`, whatever its n. An empty or unknown archived counts as open.
///   Where they are on each system is the platform's, not written here.
/// Not read: a folder that can't be opened (closed), a database the query fails on (broken).
///   No folder, or no `state_<n>.sqlite` in it, is absent, even while Codex runs.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs records_not_there_are_absent_and_broken_ones_are_unreadable;
///   tests/worktrees.rs an_open_codex_thread_holds_its_worktree_and_an_archived_one_does_not,
///   an_unreadable_codex_record_is_reported_and_keeps_every_worktree;
///   tests/cases.rs a_holders_records_that_changed_format_are_unknown_and_the_rest_stays_offered;
///   tests/evidence.rs newer_codex_and_quiet_claude, unreadable_codex,
///   codex_unknown_time_and_quiet_session, codex_committed_wal;
///   tests/interfaces.rs a_holder_whose_records_are_broken_is_first_and_marked;
///   tests/holders_out.rs taking_a_holder_out_offers_exactly_these
pub const AGENT: Holder = Holder {
    id: "codex",
    name: "Codex",
    programs: &["codex"],
    packages: &["@openai/codex"],
    makes: super::Makes { worktrees: Some(".codex/worktrees"), data: &[("Codex", ".codex/sessions", "chats")], ..super::Makes::NONE },
    records: &[super::Records { what: "chats", home: ".codex", place: |cfg| super::chat_place(cfg, "codex"), read: chats }],
    ..Holder::NONE
};

/// Codex keeps its threads in `state_<n>.sqlite`: private data, not a published interface.
fn chats(dir: &Path) -> Read {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Absent,
        Err(_) => return Read::unreadable(Some(dir.into()), "closed"),
    };
    let newest = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let v: u32 = n.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((v, e.path()))
        })
        .max_by_key(|(v, _)| *v);
    let Some((_, db)) = newest else { return Read::Absent };
    let Some(rows) = crate::sqlite::rows(&db, "select cwd, title, updated_at, archived from threads") else {
        return Read::unreadable(Some(db), "broken");
    };
    let talks: Vec<Talk> = rows
        .iter()
        // An empty or unknown value doesn't say it is archived.
        .filter(|r| r.get("archived").and_then(|v| v.as_i64()).is_none_or(|a| a == 0))
        .filter_map(|r| {
            Some(Talk {
                cwd: canon(Path::new(r.get("cwd")?.as_str()?)),
                title: r.get("title").and_then(|v| v.as_str()).unwrap_or("").into(),
                at: r.get("updated_at").and_then(|v| v.as_u64()),
            })
        })
        .collect();
    Read::Read { place: db, total: rows.len(), open: talks.len(), states: talks.into_iter().map(State::Conversation).collect() }
}
