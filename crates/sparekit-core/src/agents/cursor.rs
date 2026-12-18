//! Cursor, called Grok Build since 2026-11-30: the app and its `cursor-agent` command.

use super::{link, missing, Agent, Chats, Talk};
use crate::platform::sqlite_rows;
use crate::util::canon;
use std::path::{Path, PathBuf};

pub const AGENT: Agent = Agent {
    id: "cursor",
    name: "Cursor",
    programs: &["cursor-agent"],
    apps: &["Cursor", "Grok Build"],
    // Its command brings its own `node`, and runs an `index.js` beside it.
    is: Some(|path| path.contains("/cursor-agent/versions/")),
    worktrees: Some(".cursor/worktrees"),
    chats: Some(("Library/Application Support/Cursor", chats)),
    data: &[("Cursor", "Library/Application Support/Cursor/User", "app")],
    link: Some(connect),
    ..Agent::NONE
};

/// Cursor lists its chats in `composerHeaders`, and each chat's own data names the worktree
/// it works in, or keeps after its changes were applied. A version that kept its chats
/// another way has chats sparekit can't place, which is a list that couldn't be read.
fn chats(dir: &Path) -> Chats {
    let db = dir.join("User/globalStorage/state.vscdb");
    if missing(&db) {
        return Chats::Absent;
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
            Some(c) if c.is_empty() => Chats::Read { path: db, total: 0, open: 0, talks: vec![] },
            _ => Chats::Unreadable { path: Some(db), how: "version" },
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
        return Chats::Unreadable { path: Some(db), how: "broken" };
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
    Chats::Read { path: db, total: list.len(), open: n, talks }
}

fn connect(home: &Path, path: &str) -> Option<link::AgentLink> {
    home.join(".cursor").is_dir().then(|| link::in_json("Cursor (Grok Build)", home, "~/.cursor/mcp.json", path))
}
