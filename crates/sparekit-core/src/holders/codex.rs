//! Codex: the `codex` command and the Codex app.

use super::{Read, State, Holder, Talk};
use crate::util::canon;
use std::path::Path;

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
