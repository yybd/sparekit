//! sparekit's MCP server, as an interface: which clients of this machine have it, so the
//! page offers to connect only those that don't. Their settings are read and never written,
//! and nothing of them is kept or shown but whether sparekit is in there.
//!
//! A client is a program sparekit is talked to from. That one of them is also a holder
//! (`holders`), a program that uses resources, is a fact about it there, not here.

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
    /// The file already lists servers, and `how` goes among them.
    pub among: bool,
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
pub enum Found {
    Yes,
    No,
    /// It is in there, but its program is gone.
    Stale,
    Unknown,
}

impl Found {
    pub fn connected(self) -> Option<bool> {
        match self {
            Found::Yes => Some(true),
            Found::No | Found::Stale => Some(false),
            Found::Unknown => None,
        }
    }
}

/// Every client sparekit's MCP server can be connected to, in the order they are offered.
/// Each one says whether it is on this machine, whether sparekit is in it, and how to add it.
pub const CLIENTS: &[fn(&Path, &str) -> Option<AgentLink>] = &[claude_code, codex, antigravity, cursor];

/// Every client that can be connected and is on this machine.
pub fn links(home: &Path, server: &Path) -> Vec<AgentLink> {
    let path = server.to_string_lossy();
    CLIENTS.iter().filter_map(|c| c(home, &path)).collect()
}
/// Claude Code is offered always: it is what most people run sparekit from.
fn claude_code(home: &Path, path: &str) -> Option<AgentLink> {
    let (found, _) = json(&home.join(".claude.json"));
    let add = format!("claude mcp add --scope user sparekit -- {}", crate::web::shell_word(path));
    let how = if found == Found::Stale { format!("claude mcp remove --scope user sparekit && {add}") } else { add };
    Some(AgentLink { name: crate::holders::claude::CODE.name, connected: found.connected(), how, file: None, among: false })
}

/// Codex may be the app alone, with no `codex` in the terminal: what is offered writes the
/// same lines `codex mcp add` does, and needs no such command. Only where adding lines at the
/// end can't break the file, and by hand otherwise.
fn codex(home: &Path, path: &str) -> Option<AgentLink> {
    if !home.join(".codex").is_dir() {
        return None;
    }
    let text = read(&home.join(".codex/config.toml"));
    let found = text.as_ref().map_or(Found::Unknown, |t| t.as_deref().map_or(Found::No, toml));
    let inline = text.iter().flatten().flat_map(|t| t.lines()).map(str::trim).any(|l| l.starts_with("mcp_servers") || l.starts_with("[mcp_servers]"));
    let plain = path.chars().all(|c| c.is_alphanumeric() || "/._-+@ ".contains(c));
    let file = "~/.codex/config.toml";
    let made = |how, file| AgentLink { name: crate::holders::codex::AGENT.name, connected: found.connected(), how, file, among: false };
    Some(if found == Found::No && !inline && plain {
        made(format!(r#"printf '\n[mcp_servers.sparekit]\ncommand = "{path}"\n' >> {file}"#), None)
    } else {
        made(format!("[mcp_servers.sparekit]\ncommand = {}", serde_json::Value::from(path)), Some(file))
    })
}

fn cursor(home: &Path, path: &str) -> Option<AgentLink> {
    home.join(".cursor").is_dir().then(|| in_json("Cursor (Grok Build)", home, "~/.cursor/mcp.json", path))
}

fn antigravity(home: &Path, path: &str) -> Option<AgentLink> {
    let here = [".gemini/config", ".gemini/antigravity", ".gemini/antigravity-cli", ".gemini/antigravity-ide"];
    here.iter().any(|d| home.join(d).is_dir()).then(|| in_json(crate::holders::antigravity::AGENT.name, home, "~/.gemini/config/mcp_config.json", path))
}


/// An agent whose settings are a JSON file with `mcpServers` in it.
pub fn in_json(name: &'static str, home: &Path, file: &'static str, path: &str) -> AgentLink {
    let (found, among) = json(&home.join(&file[2..]));
    let entry = serde_json::json!({"command": path});
    let how = if among { format!("\"sparekit\": {entry},") } else { serde_json::json!({"mcpServers": {"sparekit": entry}}).to_string() };
    AgentLink { name, connected: found.connected(), how, file: Some(file), among }
}

/// None when it couldn't be read, and nothing inside when there is no such file.
pub fn read(path: &Path) -> Option<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Some(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(None),
        Err(_) => None,
    }
}

/// Also whether other servers are listed there.
pub fn json(path: &Path) -> (Found, bool) {
    let text = match read(path) {
        None => return (Found::Unknown, false),
        Some(None) => return (Found::No, false),
        Some(Some(t)) if t.trim().is_empty() => return (Found::No, false),
        Some(Some(t)) => t,
    };
    let Ok(s) = serde_json::from_str::<Settings>(&text) else { return (Found::Unknown, false) };
    let ours = s.servers.iter().filter(|(k, v)| is_ours(k, v.command.as_deref()));
    (judge(ours.map(|(_, v)| v.command.clone())), !s.servers.is_empty())
}

/// The tables of `[mcp_servers.<name>]` and the `command` of each: all that is needed of it.
pub fn toml(text: &str) -> Found {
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
        assert_eq!(state(), [("Claude Code", Some(false)), ("Codex", Some(false)), ("Cursor (Grok Build)", Some(false))]);

        let path = server.display();
        // Written as JSON writes it: a Windows path's `\` escaped.
        let json_path = serde_json::Value::from(path.to_string()).to_string();
        put(".claude.json", format!(r#"{{"projects":{{"/w":{{}}}},"mcpServers":{{"other":{{"url":"http://x"}},"sparekit":{{"command":{json_path}}}}}}}"#));
        put(".codex/config.toml", format!("model = \"m\"\n[mcp_servers.cleaner]\ncommand = \"{path}\"\n[mcp_servers.cleaner.env]\nA = \"b\"\n"));
        put(".cursor/mcp.json", r#"{"mcpServers":{"other":{"command":"npx"}}}"#.into());
        assert_eq!(state(), [("Claude Code", Some(true)), ("Codex", Some(true)), ("Cursor (Grok Build)", Some(false))]);

        // A project that happens to be called sparekit is no connection, and neither is text
        // that can't be read.
        put(".codex/config.toml", "[projects.\"/w/sparekit\"]\ntrust_level = \"trusted\"\n".into());
        put(".cursor/mcp.json", "{ // a comment\n}".into());
        assert_eq!(state()[1..], [("Codex", Some(false)), ("Cursor (Grok Build)", None)]);
    }

    /// What is offered has to leave the file readable, and connect.
    #[test]
    #[cfg(unix)]
    fn what_is_offered_connects() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let server = home.join("sparekit-mcp");
        std::fs::write(&server, "").unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".gemini/config")).unwrap();
        let (toml, mcp) = (home.join(".codex/config.toml"), home.join(".gemini/config/mcp_config.json"));
        std::fs::write(&toml, "[mcp_servers.other]\ncommand = \"npx\"").unwrap();
        std::fs::write(&mcp, r#"{"mcpServers":{"web":{"serverUrl":"http://x"}}}"#).unwrap();
        let get = |n: &str| links(home, &server).into_iter().find(|l| l.name == n).unwrap();

        let c = get("Codex");
        assert_eq!((c.connected, c.file), (Some(false), None));
        let ok = std::process::Command::new("/bin/sh").args(["-c", &c.how]).env("HOME", home).status().unwrap();
        assert!(ok.success());
        assert!(std::fs::read_to_string(&toml).unwrap().starts_with("[mcp_servers.other]\ncommand = \"npx\"\n[mcp_servers.sparekit]\n"));
        assert_eq!(get("Codex").connected, Some(true));
        // A second table of the same name would break the file: that one is done by hand.
        std::fs::write(&toml, "[mcp_servers.sparekit]\ncommand = \"/gone/sparekit-mcp\"\n").unwrap();
        assert_eq!((get("Codex").connected, get("Codex").file), (Some(false), Some("~/.codex/config.toml")));
        std::fs::write(&toml, "[mcp_servers]\nother = { command = \"npx\" }\n").unwrap();
        assert!(get("Codex").file.is_some());

        let a = get("Antigravity");
        assert!(a.among && a.connected == Some(false));
        std::fs::write(&mcp, format!(r#"{{"mcpServers":{{{}"web":{{"serverUrl":"http://x"}}}}}}"#, a.how)).unwrap();
        assert_eq!(get("Antigravity").connected, Some(true));
        std::fs::remove_file(&mcp).unwrap();
        std::fs::write(&mcp, get("Antigravity").how).unwrap();
        assert_eq!(get("Antigravity").connected, Some(true));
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
