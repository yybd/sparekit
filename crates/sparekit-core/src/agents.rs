//! Which coding agents of this machine have sparekit's MCP server, so the page offers to
//! connect only those that don't. The agents' settings are read and never written, and
//! nothing of them is kept or shown but whether sparekit is in there.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentLink {
    pub name: &'static str,
    /// None when its settings couldn't be read.
    pub connected: Option<bool>,
    /// What connects it: a command for the terminal, or the text to put in `file`.
    pub how: String,
    pub file: Option<&'static str>,
}

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default, rename = "mcpServers")]
    servers: BTreeMap<String, Server>,
}

#[derive(Default, Deserialize)]
struct Server {
    command: Option<String>,
}

/// What an agent's settings say of sparekit.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Found {
    Yes,
    No,
    /// It is in there, but its program is gone.
    Stale,
    Unknown,
}

/// Claude Code always, and Codex and Cursor when they are on this machine.
pub fn links(home: &Path, server: &Path) -> Vec<AgentLink> {
    let quoted = crate::web::shell_word(&server.to_string_lossy());
    let link = |name, found, add: String, remove: &str| AgentLink {
        name,
        connected: match found {
            Found::Yes => Some(true),
            Found::No | Found::Stale => Some(false),
            Found::Unknown => None,
        },
        how: if found == Found::Stale { format!("{remove} && {add}") } else { add },
        file: None,
    };
    let mut out = vec![link(
        "Claude Code",
        json(&home.join(".claude.json")),
        format!("claude mcp add --scope user sparekit -- {quoted}"),
        "claude mcp remove --scope user sparekit",
    )];
    if home.join(".codex").is_dir() {
        let found = read(&home.join(".codex/config.toml")).map_or(Found::Unknown, |t| t.map_or(Found::No, |t| toml(&t)));
        out.push(link("Codex", found, format!("codex mcp add sparekit -- {quoted}"), "codex mcp remove sparekit"));
    }
    if home.join(".cursor").is_dir() {
        let text = serde_json::json!({"mcpServers": {"sparekit": {"command": server.to_string_lossy()}}}).to_string();
        let found = json(&home.join(".cursor/mcp.json"));
        out.push(AgentLink { how: text, file: Some("~/.cursor/mcp.json"), ..link("Cursor", found, String::new(), "") });
    }
    out
}

/// None when it couldn't be read, and nothing inside when there is no such file.
fn read(path: &Path) -> Option<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Some(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(None),
        Err(_) => None,
    }
}

fn json(path: &Path) -> Found {
    let text = match read(path) {
        None => return Found::Unknown,
        Some(None) => return Found::No,
        Some(Some(t)) if t.trim().is_empty() => return Found::No,
        Some(Some(t)) => t,
    };
    let Ok(s) = serde_json::from_str::<Settings>(&text) else { return Found::Unknown };
    let ours = s.servers.iter().filter(|(k, v)| is_ours(k, v.command.as_deref()));
    judge(ours.map(|(_, v)| v.command.clone()))
}

/// The tables of `[mcp_servers.<name>]` and the `command` of each: all that is needed of it.
fn toml(text: &str) -> Found {
    let mut servers: Vec<(String, Option<String>)> = Vec::new();
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            let name = line.strip_prefix("[mcp_servers.").and_then(|r| r.split(']').next()).map(|n| n.trim_matches(['"', '\'']));
            inside = name.is_some_and(|n| !n.contains('.'));
            if let Some(n) = name.filter(|_| inside) {
                servers.push((n.into(), None));
            }
        } else if let (true, Some((key, value))) = (inside, line.split_once('=')) {
            if key.trim() == "command" {
                let v = value.trim();
                let quote = v.chars().next().filter(|c| matches!(c, '"' | '\''));
                if let (Some(q), Some(last)) = (quote, servers.last_mut()) {
                    last.1 = v[1..].split(q).next().map(String::from);
                }
            }
        }
    }
    judge(servers.into_iter().filter(|(k, v)| is_ours(k, v.as_deref())).map(|(_, v)| v))
}

fn is_ours(name: &str, command: Option<&str>) -> bool {
    name == "sparekit" || command.is_some_and(|c| Path::new(c).file_name().is_some_and(|f| f == "sparekit-mcp"))
}

/// One whose program is in place is enough. A command that isn't a whole path is found by the
/// agent's own PATH, which isn't known here: it counts.
fn judge(commands: impl Iterator<Item = Option<String>>) -> Found {
    let mut found = Found::No;
    for c in commands {
        let there = c.is_none_or(|c| !c.starts_with('/') || Path::new(&c).is_file());
        if there {
            return Found::Yes;
        }
        found = Found::Stale;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_agent_without_sparekit_is_offered_it() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let server = home.join("bin/sparekit-mcp");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(&server, "").unwrap();
        let put = |f: &str, text: String| std::fs::write(home.join(f), text).unwrap();
        let state = || links(home, &server).into_iter().map(|l| (l.name, l.connected)).collect::<Vec<_>>();

        // Nothing is installed: Claude Code is still offered.
        assert_eq!(state(), [("Claude Code", Some(false))]);
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        assert_eq!(state(), [("Claude Code", Some(false)), ("Codex", Some(false)), ("Cursor", Some(false))]);

        let path = server.display();
        put(".claude.json", format!(r#"{{"projects":{{"/w":{{}}}},"mcpServers":{{"other":{{"url":"http://x"}},"sparekit":{{"command":"{path}"}}}}}}"#));
        put(".codex/config.toml", format!("model = \"m\"\n[mcp_servers.cleaner]\ncommand = \"{path}\"\n[mcp_servers.cleaner.env]\nA = \"b\"\n"));
        put(".cursor/mcp.json", r#"{"mcpServers":{"other":{"command":"npx"}}}"#.into());
        assert_eq!(state(), [("Claude Code", Some(true)), ("Codex", Some(true)), ("Cursor", Some(false))]);

        // A project that happens to be called sparekit is no connection, and neither is text
        // that can't be read.
        put(".codex/config.toml", "[projects.\"/w/sparekit\"]\ntrust_level = \"trusted\"\n".into());
        put(".cursor/mcp.json", "{ // a comment\n}".into());
        assert_eq!(state()[1..], [("Codex", Some(false)), ("Cursor", None)]);
    }

    #[test]
    fn one_whose_program_is_gone_is_taken_out_first() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join(".claude.json"), r#"{"mcpServers":{"sparekit":{"command":"/gone/sparekit-mcp"}}}"#).unwrap();
        let l = &links(t.path(), Path::new("/new place/sparekit-mcp"))[0];
        assert_eq!(l.connected, Some(false));
        assert_eq!(l.how, "claude mcp remove --scope user sparekit && claude mcp add --scope user sparekit -- '/new place/sparekit-mcp'");
    }
}
