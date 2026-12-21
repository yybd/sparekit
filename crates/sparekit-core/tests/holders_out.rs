//! What taking each holder out of the code would offer, on the made-up machine with records
//! of the holders that keep them. A holder keeps things by what its records say; taken out,
//! those records aren't read, and what they kept is judged without them. Each holder's cost
//! is written here, so it is known before one is taken out. This is a file of its own:
//! leaving a holder out holds for the whole program, and no other test may run beside it.
//!
//! Unix only until stage 9.3 opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

mod fixture;
use fixture::{git, Layout, Machine};
use sparekit_core::{Resource, ScanReport};
use std::fs;

/// The made-up machine, and records that keep: a lease of the Claude app on a worktree, and
/// a Codex conversation open in another. Claude Code's session is the fixture's own.
fn machine() -> Machine {
    let mut m = Machine::full(Layout::Linux);
    let app = m.home.join("Developer/app");
    let done = app.join(".claude/worktrees/done");
    let talk = m.home.join("Developer/app-talk");
    git(&app, &["worktree", "add", "-q", "-b", "talk", talk.to_str().unwrap()]);
    m.age();
    let desktop = m.home.join(m.place("claude-app").unwrap());
    let reg = serde_json::json!({ "schemaVersion": 2, "worktrees": { "w1": { "path": done, "leasedBy": "local_s1" } } });
    fs::write(desktop.join("git-worktrees.json"), reg.to_string()).unwrap();
    let sess = serde_json::json!({ "sessionId": "local_s1", "title": "Fix the parser", "isArchived": false, "lastActivityAt": 1_000_000_000_000u64 });
    fs::write(desktop.join("claude-code-sessions/a/o/local_s1.json"), sess.to_string()).unwrap();
    let codex = m.home.join(".codex");
    fs::create_dir_all(&codex).unwrap();
    let c = rusqlite::Connection::open(codex.join("state_5.sqlite")).unwrap();
    c.execute_batch(&format!(
        "create table threads (id text primary key, cwd text not null, title text not null, updated_at integer not null, archived integer not null default 0);
         insert into threads values ('t1', '{}', 'Write the tests', strftime('%s','now'), 0);",
        talk.display()
    ))
    .unwrap();
    m.cfg.chat_dir("codex", codex);
    m
}

/// Each resource of the machine, sessions included, by kind and place: whether it is offered.
fn answers(m: &Machine, r: &ScanReport) -> Vec<(String, bool)> {
    let home = m.home.to_string_lossy().into_owned();
    let place = |i: &Resource| i.path.as_ref().map(|p| p.to_string_lossy().replace(&home, "~")).unwrap_or_else(|| i.name.clone());
    let mut out: Vec<(String, bool)> = m
        .mine(r)
        .into_iter()
        .filter(|i| !i.kind.starts_with("proc-") || i.kind == "proc-session")
        .map(|i| (format!("{} {}", i.kind, place(i)), i.removable))
        .collect();
    out.sort();
    out
}

#[test]
fn taking_a_holder_out_offers_exactly_these() {
    let m = machine();
    let all = answers(&m, &m.scan());
    // What the records keep is kept while every holder is there.
    for (what, offered) in &all {
        if what.contains("worktrees/done") || what.contains("app-talk") {
            assert!(!offered, "{what} is offered with every holder there");
        }
    }
    let mut seen = vec![];
    for id in sparekit_core::holder_ids() {
        sparekit_core::leave_out_holder(Some(id));
        let without = answers(&m, &m.scan());
        sparekit_core::leave_out_holder(None);
        let offered: Vec<String> =
            without.iter().filter(|(w, o)| *o && all.iter().any(|(a, was)| a == w && !was)).map(|(w, _)| w.clone()).collect();
        seen.push((id, offered));
    }
    let shown: Vec<String> = seen.iter().map(|(id, c)| format!("{id}: {c:?}")).collect();
    for (id, offered) in &seen {
        assert_eq!(offered, &expected(id), "taking {id} out offers otherwise:\n{}", shown.join("\n"));
    }
}

/// What taking each holder out offers that was kept. A new holder says here what it keeps.
fn expected(id: &str) -> Vec<String> {
    let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    match id {
        "claude-desktop" => v(&["worktree ~/Developer/app/.claude/worktrees/done"]),
        "codex" => v(&["worktree ~/Developer/app-talk"]),
        // Claude Code taken out: its session's record isn't read, so nothing says it is quiet,
        // and the session goes from offered to kept. The rest keep nothing on this machine.
        _ => v(&[]),
    }
}
