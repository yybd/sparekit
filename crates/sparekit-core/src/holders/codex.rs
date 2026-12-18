//! Codex: the `codex` command and the Codex app.

use super::{Chats, Holder, Talk};
use crate::util::canon;
use std::path::Path;

pub const AGENT: Holder = Holder {
    id: "codex",
    name: "Codex",
    programs: &["codex"],
    packages: &["@openai/codex"],
    worktrees: Some(".codex/worktrees"),
    chats: Some((".codex", chats)),
    data: &[("Codex", ".codex/sessions", "chats")],
    ..Holder::NONE
};

/// Codex keeps its threads in `state_<n>.sqlite`: private data, not a published interface.
fn chats(dir: &Path) -> Chats {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Chats::Absent,
        Err(_) => return Chats::Unreadable { path: Some(dir.into()), how: "closed" },
    };
    let newest = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let v: u32 = n.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((v, e.path()))
        })
        .max_by_key(|(v, _)| *v);
    let Some((_, db)) = newest else { return Chats::Absent };
    let Some(rows) = crate::platform::sqlite_rows(&db, "select cwd, title, updated_at, archived from threads") else {
        return Chats::Unreadable { path: Some(db), how: "broken" };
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
    Chats::Read { path: db, total: rows.len(), open: talks.len(), talks }
}
