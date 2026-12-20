//! Antigravity: the app, its `agy` command, and its editor.

use super::{file_uri, missing, Read, State, Holder, Talk};
use crate::sqlite::rows as sqlite_rows;
use crate::util::canon;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Program: Antigravity, told by its program `agy`, and by a `language_server…` program whose
///   path has `/Antigravity` in it (what runs its own window's agents). No app name is listed.
/// Records: its conversations, in a `conversation_summaries.db` of its app, of `agy` and of its
///   editor (conversation_id, title, workspace_uris as a JSON list of file addresses,
///   last_modified_time); archived marks come from its `conversations_fts` table, and without
///   that table every conversation counts as open. A conversation one list archives and another
///   shows going on after is open. Where they are on each system is the platform's, not
///   written here.
/// Not read: a list the query fails on, or whose workspace_uris isn't a JSON list (broken).
///   None of the three there is absent.
/// Processes under a session: none told by it; the rest is Unknown.
/// Tested by: src/holders/mod.rs records_not_there_are_absent_and_broken_ones_are_unreadable;
///   tests/worktrees.rs
///   an_open_antigravity_conversation_holds_its_worktree_and_an_archived_one_does_not;
///   tests/evidence.rs conflicting_antigravity, antigravity_equal_instants_with_different_offsets;
///   src/holders/shown.rs agents_are_known_by_program_and_by_script
pub const AGENT: Holder = Holder {
    id: "antigravity",
    name: "Antigravity",
    programs: &["agy"],
    // What runs the agents of Antigravity's own window. Other editors have one of this name.
    is: Some(|path| path.rsplit('/').next().is_some_and(|n| n.starts_with("language_server")) && path.contains("/Antigravity")),
    makes: super::Makes { worktrees: Some(".gemini/antigravity/worktrees"), data: &[("Gemini and Antigravity", ".gemini", "app")], ..super::Makes::NONE },
    records: &[super::Records { what: "chats", home: ".gemini", place: |cfg| super::chat_place(cfg, "antigravity"), read: chats }],
    ..Holder::NONE
};

/// Antigravity's app and its `agy` command each keep a `conversation_summaries.db`, with much
/// the same conversations in both.
///
/// The lists can disagree. One that marks a conversation archived is believed only while no
/// other list shows the conversation going on after it: a conversation archived in the app
/// and taken up again from the command is open.
fn chats(dir: &Path) -> Read {
    let dbs: Vec<PathBuf> = ["antigravity", "antigravity-cli", "antigravity-ide"]
        .iter()
        .map(|d| dir.join(d).join("conversation_summaries.db"))
        .filter(|p| !missing(p))
        .collect();
    let Some(first) = dbs.first().cloned() else { return Read::Absent };
    let mut seen = HashMap::<String, (Vec<PathBuf>, String, Option<u64>)>::new();
    // For each conversation, when each list last saw it: the lists that call it archived, and
    // the ones that don't.
    let mut marks = HashMap::<String, (Vec<Option<u64>>, Vec<Option<u64>>)>::new();
    for db in &dbs {
        let mut here = Vec::new();
        let list = sqlite_rows(
            db,
            "select conversation_id id, title, workspace_uris dirs, \
             cast(strftime('%s', last_modified_time) as integer) at from conversation_summaries",
        );
        let read = list.is_some_and(|list| {
            list.iter().all(|r| {
                let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let dirs = match text("dirs") {
                    "" => vec![],
                    d => match serde_json::from_str::<Option<Vec<String>>>(d) {
                        Ok(v) => v.unwrap_or_default(),
                        Err(_) => return false,
                    },
                };
                let at = r.get("at").and_then(|v| v.as_u64());
                here.push((text("id").to_string(), at));
                let e = seen.entry(text("id").into()).or_default();
                e.0.extend(dirs.iter().filter_map(|d| file_uri(d)).map(|d| canon(&d)));
                e.1 = if e.1.is_empty() { text("title").into() } else { std::mem::take(&mut e.1) };
                e.2 = e.2.max(at);
                true
            })
        });
        if !read {
            return Read::unreadable(Some(db.clone()), "broken");
        }
        // Kept in its search table. Without it every conversation counts as open.
        let done = "select conversation_id id from conversations_fts group by 1 having max(cast(archived as integer)) = 1";
        let done: HashSet<String> =
            sqlite_rows(db, done).unwrap_or_default().iter().filter_map(|r| Some(r.get("id")?.as_str()?.to_string())).collect();
        for (id, at) in here {
            let m = marks.entry(id.clone()).or_default();
            if done.contains(&id) { m.0.push(at) } else { m.1.push(at) }
        }
    }
    let archived = |id: &String| {
        let Some((done, open)) = marks.get(id) else { return false };
        let last = done.iter().flatten().max();
        // A time that can't be read may be after the archiving.
        !done.is_empty() && open.iter().all(|at| matches!((at, last), (Some(at), Some(last)) if at <= last))
    };
    let total = seen.len();
    let (mut open, mut talks) = (0, Vec::new());
    for (_, (mut dirs, title, at)) in seen.into_iter().filter(|(id, _)| !archived(id)) {
        open += 1;
        dirs.sort();
        dirs.dedup();
        talks.extend(dirs.into_iter().map(|cwd| Talk { cwd, title: title.clone(), at }));
    }
    Read::Read { place: first, total, open, states: talks.into_iter().map(State::Conversation).collect() }
}
