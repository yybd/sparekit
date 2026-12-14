//! sparekit-mcp: `scan`, `explain` and `remove` over MCP (JSON-RPC on stdio), on top of
//! sparekit-core. Removal asks the user through elicitation when the client supports it;
//! otherwise the tool demands `confirm: true`, which the agent may only set after the
//! user agreed in the conversation.

use serde_json::{json, Value};
use sparekit_core::util::{human, tilde};
use sparekit_core::{explain, remove, scan, Config, ScanReport, State};
use std::io::{BufRead, Lines, StdinLock, Write};
use std::path::PathBuf;

const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL: &str = "2025-06-18";

struct Server {
    cfg: Config,
    lines: Lines<StdinLock<'static>>,
    elicitation: bool,
    next_id: u64,
}

fn main() {
    let mut s = Server {
        cfg: Config::from_env(),
        lines: std::io::stdin().lock().lines(),
        elicitation: false,
        next_id: 1,
    };
    while let Some(Ok(line)) = s.lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                send(&json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("parse error: {e}")}}));
                continue;
            }
        };
        let (Some(method), Some(id)) = (msg.get("method").and_then(Value::as_str), msg.get("id")) else {
            continue; // Notifications, and responses nobody waits for.
        };
        let id = id.clone();
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let reply = match method {
            "initialize" => Ok(s.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(tools()),
            "tools/call" => Ok(s.call(&params)),
            _ => Err((-32601, format!("unknown method {method}"))),
        };
        match reply {
            Ok(result) => send(&json!({"jsonrpc":"2.0","id":id,"result":result})),
            Err((code, m)) => send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":m}})),
        }
    }
}

fn send(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn text(t: String, is_error: bool) -> Value {
    json!({"content":[{"type":"text","text":t}],"isError":is_error})
}

fn tools() -> Value {
    json!({"tools":[
      {
        "name":"scan",
        "title":"Find agent worktrees",
        "description":"Find git worktrees left by coding agents (Claude Code, Cursor, Codex) and classify each: size, branch, merged into the default branch (squash merges included), uncommitted changes, a process working inside it, held by an open agent session, locked. Removes nothing. Returns ids that `explain` and `remove` accept.",
        "inputSchema":{"type":"object","properties":{
          "roots":{"type":"array","items":{"type":"string"},"description":"Folders to look in. Default: ~/Developer, ~/Projects, ~/code, ~/src (those that exist)."},
          "recent_days":{"type":"integer","minimum":1,"description":"A worktree no host record covers counts as held if touched within this many days. Default 7."}
        }},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}
      },
      {
        "name":"explain",
        "title":"Explain a worktree",
        "description":"Explain one worktree from the last scan: what it is, who made it, whether it is merged, and why it is or isn't safe to remove.",
        "inputSchema":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]},
        "annotations":{"readOnlyHint":true,"openWorldHint":false}
      },
      {
        "name":"remove",
        "title":"Remove worktrees",
        "description":"Remove worktrees by id from the last scan. Paths are not accepted. Each one is rechecked right before removal and removed with `git worktree remove` (never --force), which keeps its branch. Reports free space measured before and after. The user confirms in a dialog when the client supports it; otherwise pass confirm: true, and only after the user agreed to these exact ids in the conversation.",
        "inputSchema":{"type":"object","properties":{
          "ids":{"type":"array","items":{"type":"string"},"minItems":1},
          "dry_run":{"type":"boolean","description":"Recheck and report what would be removed, without removing."},
          "confirm":{"type":"boolean","description":"Only for clients without elicitation: the user agreed to remove these ids."}
        },"required":["ids"]},
        "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":false}
      }
    ]})
}

impl Server {
    fn initialize(&mut self, p: &Value) -> Value {
        self.elicitation = p.pointer("/capabilities/elicitation").is_some();
        let asked = p.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
        let version = if PROTOCOLS.contains(&asked) { asked } else { DEFAULT_PROTOCOL };
        if version < "2025-06-18" {
            self.elicitation = false;
        }
        json!({
          "protocolVersion": version,
          "capabilities": {"tools": {}},
          "serverInfo": {"name":"sparekit","version":env!("CARGO_PKG_VERSION")},
          "instructions": "sparekit frees disk space without losing work. Call scan first; it removes nothing. Only remove ids the user chose, and tell them that sizes overcount shared blocks while remove reports measured free space."
        })
    }

    fn call(&mut self, p: &Value) -> Value {
        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
        let args = p.get("arguments").cloned().unwrap_or(json!({}));
        match name {
            "scan" => self.scan(&args),
            "explain" => self.explain(&args),
            "remove" => self.remove(&args),
            _ => text(format!("unknown tool {name}"), true),
        }
    }

    fn scan(&self, a: &Value) -> Value {
        let mut cfg = self.cfg.clone();
        if let Some(d) = a.get("recent_days").and_then(Value::as_u64) {
            cfg.recent_days = d.clamp(1, 3650) as u32;
        }
        let roots: Vec<PathBuf> = match a.get("roots").and_then(Value::as_array) {
            Some(list) if !list.is_empty() => list
                .iter()
                .filter_map(Value::as_str)
                .map(expand)
                .collect(),
            _ => Config::default_roots(),
        };
        if roots.is_empty() {
            return text("No folder to scan. Pass roots.".into(), true);
        }
        match scan(&cfg, &roots) {
            Ok(r) => text(summary(&r), false),
            Err(e) => text(e, true),
        }
    }

    fn explain(&self, a: &Value) -> Value {
        let Some(id) = a.get("id").and_then(Value::as_str) else {
            return text("id is required".into(), true);
        };
        match State::new(&self.cfg.state_dir).load_scan() {
            Ok(r) => match r.worktrees.iter().find(|w| w.id == id) {
                Some(w) => text(explain(w), false),
                None => text(format!("{id} isn't an id from the last scan."), true),
            },
            Err(e) => text(e, true),
        }
    }

    fn remove(&mut self, a: &Value) -> Value {
        let ids: Vec<String> = a
            .get("ids")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            return text("ids is required".into(), true);
        }
        let dry = a.get("dry_run").and_then(Value::as_bool).unwrap_or(false);

        // First a dry run: it rechecks every id, so the user is asked only about what
        // would actually go.
        let preview = match remove(&self.cfg, &ids, true, "mcp") {
            Ok(r) => r,
            Err(e) => return text(e, true),
        };
        let ok: Vec<_> = preview.results.iter().filter(|r| r.outcome == "would-remove").collect();
        let refused: Vec<String> = preview
            .results
            .iter()
            .filter(|r| r.outcome != "would-remove")
            .map(|r| format!("{} kept: {}", r.id, r.reason.as_deref().unwrap_or("")))
            .collect();
        if dry || ok.is_empty() {
            let mut t: Vec<String> = ok
                .iter()
                .map(|r| format!("{} would be removed: {}", r.id, r.path.as_deref().map(tilde).unwrap_or_default()))
                .collect();
            t.extend(refused);
            return text(t.join("\n"), !dry && ok.is_empty());
        }

        let list: Vec<String> = ok
            .iter()
            .map(|r| {
                format!(
                    "- {} ({})",
                    r.path.as_deref().map(tilde).unwrap_or_default(),
                    r.size_bytes.map(human).unwrap_or_else(|| "?".into())
                )
            })
            .collect();
        let message = format!(
            "Remove {} worktree(s)? Each is clean and its branch stays; its build folders are deleted.\n{}",
            ok.len(),
            list.join("\n")
        );
        let confirmed = if self.elicitation {
            match self.elicit(&message) {
                Ok(true) => true,
                Ok(false) => return text("The user declined. Nothing was removed.".into(), false),
                Err(e) => return text(format!("Couldn't ask the user ({e}). Nothing was removed."), true),
            }
        } else {
            a.get("confirm").and_then(Value::as_bool) == Some(true)
        };
        if !confirmed {
            return text(
                format!("{message}\n\nNothing was removed. Show the user this list; if they agree, call remove again with confirm: true."),
                false,
            );
        }

        let chosen: Vec<String> = ok.iter().map(|r| r.id.clone()).collect();
        match remove(&self.cfg, &chosen, false, "mcp") {
            Ok(rep) => {
                let mut t: Vec<String> = rep
                    .results
                    .iter()
                    .map(|r| match r.outcome.as_str() {
                        "removed" => format!(
                            "removed {} {} (free space +{})",
                            r.id,
                            r.path.as_deref().map(tilde).unwrap_or_default(),
                            r.freed_bytes.map(|b| human(b.max(0) as u64)).unwrap_or("?".into())
                        ),
                        o => format!("{o} {}: {}", r.id, r.reason.as_deref().unwrap_or("")),
                    })
                    .collect();
                t.extend(refused);
                t.push(format!("Free space gained, measured: {}", human(rep.freed_bytes.max(0) as u64)));
                text(t.join("\n"), false)
            }
            Err(e) => text(e, true),
        }
    }

    /// Ask the user through the client. Ok(true) only on an explicit accept with confirm.
    fn elicit(&mut self, message: &str) -> Result<bool, String> {
        let id = format!("sparekit-{}", self.next_id);
        self.next_id += 1;
        send(&json!({
          "jsonrpc":"2.0","id":id,"method":"elicitation/create",
          "params":{
            "message": message,
            "requestedSchema":{"type":"object","properties":{
              "confirm":{"type":"boolean","title":"Remove them","default":false}
            },"required":["confirm"]}
          }
        }));
        for line in self.lines.by_ref() {
            let line = line.map_err(|e| e.to_string())?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            if msg.get("method").is_some() {
                if let Some(other) = msg.get("id") {
                    send(&json!({"jsonrpc":"2.0","id":other,"error":{"code":-32000,"message":"busy: waiting for the user to confirm a removal"}}));
                }
                continue;
            }
            if msg.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                continue;
            }
            if let Some(err) = msg.get("error") {
                return Err(err.get("message").and_then(Value::as_str).unwrap_or("error").to_string());
            }
            let r = msg.get("result").cloned().unwrap_or(json!({}));
            let accepted = r.get("action").and_then(Value::as_str) == Some("accept");
            let yes = r.pointer("/content/confirm").and_then(Value::as_bool) == Some(true);
            return Ok(accepted && yes);
        }
        Err("the client closed the connection".into())
    }
}

fn expand(s: &str) -> PathBuf {
    match s.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest),
        None => PathBuf::from(s),
    }
}

fn summary(r: &ScanReport) -> String {
    let t = &r.totals;
    let mut out = vec![format!(
        "{} worktree(s). Removable: {} ({}). Kept: {} ({}).",
        t.count,
        t.removable_count,
        human(t.removable_bytes),
        t.blocked_count,
        human(t.blocked_bytes)
    )];
    for w in &r.worktrees {
        let merged = match w.merged {
            Some(true) => "merged".to_string(),
            Some(false) => format!("{} unmerged commit(s)", w.ahead.unwrap_or(0)),
            None => "merge state unknown".into(),
        };
        let verdict = if w.removable {
            "removable".to_string()
        } else {
            format!("kept: {}", w.blockers.join("; "))
        };
        out.push(format!(
            "{} {} {} [{}; {}] {}",
            w.id,
            w.size_bytes.map(human).unwrap_or_else(|| "-".into()),
            tilde(&w.path),
            w.branch.as_deref().unwrap_or("detached"),
            merged,
            verdict
        ));
    }
    out.extend(r.notes.iter().map(|n| format!("note: {n}")));
    out.join("\n")
}
