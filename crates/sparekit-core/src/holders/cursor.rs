//! Cursor, called Grok Build since 2026-11-30: the app and its `cursor-agent` command.

use super::{missing, Read, State, Holder, Talk};
use crate::sqlite::rows as sqlite_rows;
use crate::util::canon;
use std::path::{Path, PathBuf};

/// Program: Cursor, told by its program `cursor-agent`, its app names `Cursor` and `Grok Build`,
///   and a program under `/cursor-agent/versions/` (the `node` its command brings).
/// Records: its chats, in `User/globalStorage/state.vscdb`, the `composerHeaders` table (name,
///   folder, isArchived, isWorktree, times) with each chat's `composerData` in `cursorDiskKV`
///   for the worktree it works in or keeps. An untitled chat's folder is not counted. The fields
///   were read from version 3.35.4's code and database, not yet from a chat that ran in a
///   worktree. Where they are on each system is the platform's, not written here.
/// Not read: chats kept the older way, in `cursorDiskKV` with no `composerHeaders` (version); a
///   database the query fails on, or an open chat in a worktree that names none (broken). No
///   database is absent; one with no chats at all is read, empty.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs records_not_there_are_absent_and_broken_ones_are_unreadable;
///   tests/worktrees.rs an_open_cursor_chat_holds_its_worktree_and_an_archived_one_does_not,
///   chats_of_a_cursor_sparekit_does_not_read_keep_every_worktree;
///   src/holders/shown.rs agents_are_known_by_program_and_by_script,
///   a_process_is_named_by_the_nearest_agent_or_app_above_it
pub const AGENT: Holder = Holder {
    id: "cursor",
    name: "Cursor",
    programs: &["cursor-agent"],
    apps: &["Cursor", "Grok Build"],
    // Its command brings its own `node`, and runs an `index.js` beside it.
    is: Some(|path| path.contains("/cursor-agent/versions/")),
    makes: super::Makes { worktrees: Some(".cursor/worktrees"), data: &[("Cursor", "{app}/Cursor/User", "app")], ..super::Makes::NONE },
    records: &[super::Records { what: "chats", home: "{app}/Cursor", place: |cfg| super::chat_place(cfg, "cursor"), read: chats }],
    ..Holder::NONE
};

/// Cursor lists its chats in `composerHeaders`, and each chat's own data names the worktree
/// it works in, or keeps after its changes were applied. A version that kept its chats
/// another way has chats sparekit can't place, which is a list that couldn't be read.
fn chats(dir: &Path) -> Read {
    let db = dir.join("User/globalStorage/state.vscdb");
    if missing(&db) {
        return Read::Absent;
    }
    let table = sqlite_rows(&db, "select name from sqlite_master where name = 'composerHeaders'");
    if table.as_ref().is_some_and(|t| t.is_empty()) {
        let kv = sqlite_rows(&db, "select name from sqlite_master where name = 'cursorDiskKV'");
        let any = match kv {
            Some(t) if t.is_empty() => Some(vec![]),
            Some(_) => sqlite_rows(&db, "select 1 n from cursorDiskKV where key like 'composerData:%' limit 1"),
            None => None,
        };
        return match any {
            Some(c) if c.is_empty() => Read::Read { place: db, total: 0, open: 0, states: vec![] },
            _ => Read::unreadable(Some(db), "version"),
        };
    }
    // The data of a chat may be large: it is only taken apart when it names a worktree.
    let list = table.and_then(|_| {
        sqlite_rows(
            &db,
            "select archived, cast(at / 1000 as integer) at, json_extract(head, '$.name') title, \
             json_extract(head, '$.workspaceIdentifier.uri.fsPath') dir, \
             json_extract(head, '$.isWorktree') and not coalesce(json_extract(head, '$.worktreeStartedReadOnly'), 0) wt, \
             json_extract(data, '$.gitWorktree.worktreePath') a, json_extract(data, '$.reservedWorktree.worktreePath') b \
             from (select h.isArchived archived, coalesce(h.lastUpdatedAt, h.createdAt) at, \
               cast(h.value as text) head, \
               case when instr(cast(k.value as text), 'orktreePath') then cast(k.value as text) end data \
               from composerHeaders h left join cursorDiskKV k on k.key = 'composerData:' || h.composerId)",
        )
    });
    let open = |r: &serde_json::Value| r.get("archived").and_then(|v| v.as_i64()).is_none_or(|a| a == 0);
    let text = |r: &serde_json::Value, k: &str| r.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    // One that works in a worktree and doesn't say which may work in any.
    let lost = |r: &serde_json::Value| {
        open(r) && r.get("wt").and_then(|v| v.as_i64()) == Some(1) && text(r, "a").is_none() && text(r, "b").is_none()
    };
    let Some(list) = list.filter(|l| !l.iter().any(lost)) else {
        return Read::unreadable(Some(db), "broken");
    };
    let (mut n, mut talks) = (0, Vec::new());
    for r in list.iter().filter(|r| open(r)) {
        n += 1;
        let title = text(r, "title");
        // Cursor opens an empty chat in every folder by itself: that one holds nothing.
        let dir = text(r, "dir").filter(|_| title.is_some());
        let mut dirs: Vec<PathBuf> = [text(r, "a"), text(r, "b"), dir].into_iter().flatten().map(|d| canon(Path::new(&d))).collect();
        dirs.sort();
        dirs.dedup();
        talks.extend(dirs.into_iter().map(|cwd| Talk {
            cwd,
            title: title.clone().unwrap_or_default(),
            at: r.get("at").and_then(|v| v.as_u64()),
        }));
    }
    Read::Read { place: db, total: list.len(), open: n, states: talks.into_iter().map(State::Conversation).collect() }
}
