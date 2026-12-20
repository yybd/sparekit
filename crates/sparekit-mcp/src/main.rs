//! sparekit-mcp: `scan`, `explain` and `remove` over MCP (JSON-RPC on stdio), on top of
//! sparekit-core.
//!
//! Transparency first: the first scan starts the live page and every result carries its
//! link, which the agent is told to give the user. Removal shows what each worktree
//! holds and what removing it costs, and asks the user directly: through elicitation
//! when the client supports it, otherwise through a system dialog. The agent can't
//! answer either one for the user.

use serde_json::{json, Value};
use sparekit_core::util::{human, human_mem, tilde};
use sparekit_core::{fact_en, kind_en, remove, remove_approved, scan, stop, stop_approved, web, Config, ScanReport, State};
use std::io::{BufRead, Lines, StdinLock, Write};
use std::path::PathBuf;

const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL: &str = "2025-06-18";

struct Server {
    cfg: Config,
    lines: Lines<StdinLock<'static>>,
    elicitation: bool,
    next_id: u64,
    page: Option<web::Page>,
}

fn main() {
    let mut s = Server {
        cfg: Config::from_env(),
        lines: std::io::stdin().lock().lines(),
        elicitation: false,
        next_id: 1,
        page: None,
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
        "title":"Find what can be spared",
        "description":"Find git worktrees left by coding agents (Claude Code, Cursor, Codex) and classify each: size and what it is made of, branch, merged into the default branch (squash merges included), uncommitted changes, a process working inside it, held by an open agent session, locked. Also finds iOS simulators and runtimes, Android emulators and system images (kept while running, recently used, or needed by another), and VMs (shown, never removed); local AI models, agents' conversations (shown only), and versions of the Android NDK, Rust and Playwright's browsers that no project needs. Also lists forgotten processes: emulators, simulators, and dev or MCP servers left running after whatever started them ended. Removes and stops nothing. Returns ids that `explain` and `remove` accept, and the link to a live page of the scan: always give the user that link.",
        "inputSchema":{"type":"object","properties":{
          "roots":{"type":"array","items":{"type":"string"},"description":"Folders to look in. Default: ~/Developer, ~/Projects, ~/code, ~/src (those that exist)."},
          "recent_days":{"type":"integer","minimum":1,"description":"Keep more than the user's settings do: whatever was used within this many days (worktrees no host record covers, scratch folders, simulators, emulators, runtimes, DerivedData, tool versions). A number below the settings changes nothing."},
          "devices":{"type":"boolean","description":"Also look at simulators, emulators and VMs. Default true."},
          "caches":{"type":"boolean","description":"Also look at build output and caches: Xcode DerivedData and device support, build folders of repos untouched for 30 days and of kept worktrees quiet for 7, package caches (shown only), old tool versions, Xcode archives (shown only). Default true."},
          "ai":{"type":"boolean","description":"Also look at local AI models and agents' data. Default true."},
          "processes":{"type":"boolean","description":"Also look for forgotten processes. Default true."}
        }},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}
      },
      {
        "name":"explain",
        "title":"Explain an item",
        "description":"Explain one id from the last scan: what it is, and why it is or isn't safe to remove, and what removing it costs.",
        "inputSchema":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]},
        "annotations":{"readOnlyHint":true,"openWorldHint":false}
      },
      {
        "name":"remove",
        "title":"Remove by id",
        "description":"Remove ids from the last scan. Paths are not accepted. Each one is rechecked right before removal. Worktrees go with `git worktree remove` (never --force), which keeps the branch; simulators and runtimes with `xcrun simctl`; Android emulators and system images to the Trash. The user is shown what each one holds and what removing it costs, and confirms directly (an elicitation, or a system dialog when the client has none). Reports free space measured before and after.",
        "inputSchema":{"type":"object","properties":{
          "ids":{"type":"array","items":{"type":"string"},"minItems":1},
          "dry_run":{"type":"boolean","description":"Recheck and report what would be removed and what it would cost, without removing."}
        },"required":["ids"]},
        "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":false}
      },
      {
        "name":"stop",
        "title":"Stop forgotten processes",
        "description":"Stop processes by id from the last scan's forgotten processes. Process ids and names are not accepted, and an agent session is refused: only the user can stop one, in the sparekit app. Each is checked again right before: still the same process, still idle, nothing connected. It is asked to end and never killed. The user is shown what each one is and confirms directly, as for `remove`.",
        "inputSchema":{"type":"object","properties":{
          "ids":{"type":"array","items":{"type":"string"},"minItems":1},
          "dry_run":{"type":"boolean","description":"Recheck and report what would be stopped, without stopping."}
        },"required":["ids"]},
        "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":false}
      },
      {
        "name":"restore",
        "title":"Put back what sparekit removed",
        "description":"Without ids: list what sparekit removed and whether each can come back. With ids: put them back. A worktree comes back from its branch (`git worktree add`) with the git-ignored files sparekit copied out before removing it; its build folders don't. Android emulators and images come back from the Trash while they are still in it. Simulators and runtimes deleted with simctl can't come back. Nothing is overwritten: if something is already at the path, it refuses.",
        "inputSchema":{"type":"object","properties":{
          "ids":{"type":"array","items":{"type":"string"}}
        }},
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}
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
          "instructions": "sparekit frees disk space and memory on a developer's machine without losing work, and shows the user everything it does. Call scan first; it removes nothing. Every scan returns the link to a live page of the result: always give the user that link, so they can open it and see what was searched, what each item holds and what removing it costs. Only remove or stop ids the user chose. Sizes overcount shared blocks; remove reports the free space it measured."
        })
    }

    fn call(&mut self, p: &Value) -> Value {
        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
        let args = p.get("arguments").cloned().unwrap_or(json!({}));
        // The user may have changed their settings since this server started.
        self.cfg = self.cfg.current();
        let mut result = match name {
            "scan" => self.scan(&args),
            "explain" => self.explain(&args),
            "remove" => self.remove(&args),
            "stop" => self.stop(&args),
            "restore" => self.restore(&args),
            _ => return text(format!("unknown tool {name}"), true),
        };
        // The desktop app's page when it is open, looked up on every call; else our own.
        let app = web::announced(&self.cfg.state_dir);
        if name == "scan" && app.is_none() && self.page.is_none() {
            self.page = web::start(&self.cfg, web::DEFAULT_PORT, std::time::Duration::from_secs(300), web::system_asker(), "page").ok();
        }
        if let Some(url) = app.or_else(|| self.page.as_ref().map(|p| p.url().to_string())) {
            let line = format!(
                "\n\nLive page: {url}\nGive the user this link: it shows what was searched, what each worktree holds and what removing it costs, and it updates itself."
            );
            if let Some(t) = result.pointer_mut("/content/0/text") {
                if let Some(s) = t.as_str() {
                    *t = Value::String(format!("{s}{line}"));
                }
            }
        }
        result
    }

    fn scan(&mut self, a: &Value) -> Value {
        self.cfg = self.cfg.current();
        let mut cfg = self.cfg.clone();
        // An agent can ask for more caution than the user's settings, never for less.
        if let Some(d) = a.get("recent_days").and_then(Value::as_u64) {
            cfg.at_least_days(d.min(3650) as u32);
        }
        if let Some(d) = a.get("devices").and_then(Value::as_bool) {
            cfg.devices &= d;
        }
        if let Some(c) = a.get("caches").and_then(Value::as_bool) {
            cfg.caches &= c;
        }
        if let Some(x) = a.get("ai").and_then(Value::as_bool) {
            cfg.ai &= x;
        }
        if let Some(x) = a.get("processes").and_then(Value::as_bool) {
            cfg.processes &= x;
        }
        let roots: Vec<PathBuf> = match a.get("roots").and_then(Value::as_array) {
            Some(list) if !list.is_empty() => list
                .iter()
                .filter_map(Value::as_str)
                .map(expand)
                .collect(),
            _ => cfg.scan_roots(),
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
            Ok(r) => match r.explain_id(id) {
                Some(t) => text(t, false),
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

        let last = State::new(&self.cfg.state_dir).load_scan().ok();
        let list: Vec<String> = ok
            .iter()
            .map(|r| {
                let path = r.path.as_deref().map(tilde).unwrap_or_default();
                let summary = last
                    .as_ref()
                    .and_then(|l| l.summary_id(&r.id))
                    .unwrap_or_default();
                format!("{path}\n{summary}")
            })
            .collect();
        let message = format!("Remove {} item(s)?\n\n{}", ok.len(), list.join("\n\n"));
        match self.ask(&message, "Remove") {
            Ok(true) => {}
            Ok(false) => return text(format!("{message}\n\nThe user declined. Nothing was removed."), false),
            Err(e) => return text(format!("Couldn't ask the user ({e}). Nothing was removed."), true),
        }

        // Only what the user was just shown: an item that changed while they were asked
        // is refused, whatever a newer scan says.
        let chosen: Vec<(String, String)> =
            ok.iter().map(|r| (r.id.clone(), r.token.clone().unwrap_or_default())).collect();
        match remove_approved(&self.cfg, &chosen, "mcp") {
            Ok(rep) => {
                let mut t: Vec<String> = rep
                    .results
                    .iter()
                    .map(|r| match r.outcome.as_str() {
                        "removed" if !r.trashed.is_empty() => {
                            let (went, frees) = sparekit_core::own_trash::went(&self.cfg);
                            format!("{went} {} {} ({frees})", r.id, r.path.as_deref().map(tilde).unwrap_or_default())
                        }
                        "removed" => format!(
                            "removed {} {} (free space +{}){}{}",
                            r.id,
                            r.path.as_deref().map(tilde).unwrap_or_default(),
                            r.freed_bytes.map(|b| human(b.max(0) as u64)).unwrap_or("?".into()),
                            if r.saved.is_some() { "; its git-ignored files were copied out first, and restore puts them back" } else { "" },
                            r.checks.iter().map(|c| format!("\n  {}", sparekit_core::proof::en(c))).collect::<String>()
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

    fn stop(&mut self, a: &Value) -> Value {
        let ids: Vec<String> = a
            .get("ids")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            return text("ids is required".into(), true);
        }
        let dry = a.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
        let line = |r: &sparekit_core::StopResult| {
            let why = r.reason.as_ref().map(|w| format!(": {w}")).unwrap_or_default();
            format!("{} {} {}{why}", r.outcome.replace('-', " "), r.id, r.name)
        };
        let preview = match stop(&self.cfg, &ids, true, "mcp") {
            Ok(r) => r,
            Err(e) => return text(e, true),
        };
        let (ok, kept): (Vec<_>, Vec<_>) = preview.iter().partition(|r| r.outcome == "would-stop");
        if dry || ok.is_empty() {
            return text(preview.iter().map(line).collect::<Vec<_>>().join("\n"), !dry && ok.is_empty());
        }
        let last = State::new(&self.cfg.state_dir).load_scan().ok();
        let list: Vec<String> =
            ok.iter().filter_map(|r| last.as_ref().and_then(|l| l.summary_id(&r.id))).collect();
        let message = format!("Stop {} process(es)?\n\n{}", ok.len(), list.join("\n"));
        match self.ask(&message, "Stop") {
            Ok(true) => {}
            Ok(false) => return text(format!("{message}\n\nThe user declined. Nothing was stopped."), false),
            Err(e) => return text(format!("Couldn't ask the user ({e}). Nothing was stopped."), true),
        }
        let chosen: Vec<(String, String)> =
            ok.iter().filter_map(|r| r.token.clone().map(|t| (r.id.clone(), t))).collect();
        match stop_approved(&self.cfg, &chosen, "mcp") {
            Ok(res) => {
                let mut t: Vec<String> = res.iter().chain(kept).map(line).collect();
                let gave: u64 = res.iter().filter(|r| r.outcome == "stopped").filter_map(|r| r.mem_bytes).sum();
                if gave > 0 {
                    t.push(format!("They held {} of RAM right before; that much came back, at most.", human_mem(gave)));
                }
                text(t.join("\n"), res.iter().any(|r| r.outcome != "stopped"))
            }
            Err(e) => text(e, true),
        }
    }

    /// Ask the user directly: through the client when it can, else in a system dialog.
    fn ask(&mut self, message: &str, verb: &str) -> Result<bool, String> {
        if self.elicitation { self.elicit(message, verb) } else { system_dialog(message, verb) }
    }

    fn restore(&mut self, a: &Value) -> Value {
        let ids: Vec<String> = a
            .get("ids")
            .and_then(Value::as_array)
            .map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            return match sparekit_core::removed(&self.cfg) {
                Ok(list) if list.is_empty() => text("Nothing removed by sparekit is waiting to be restored.".into(), false),
                Ok(list) => text(
                    list.iter()
                        .map(|r| {
                            format!(
                                "{} {} {} {}: {}",
                                r.id,
                                r.time,
                                sparekit_core::kind_en(&r.kind),
                                r.path.as_deref().map(tilde).unwrap_or_default(),
                                match (&r.why_not, &r.partly) {
                                    (Some(w), _) => format!("can't come back ({w})"),
                                    (None, Some(p)) => format!("can come back in part ({p})"),
                                    (None, None) => "can come back".into(),
                                }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                    false,
                ),
                Err(e) => text(e, true),
            };
        }
        match sparekit_core::restore(&self.cfg, &ids, "mcp") {
            Ok(res) => {
                let bad = res.iter().any(|r| r.outcome != "restored");
                let t: Vec<String> = res
                    .iter()
                    .map(|r| {
                        let mut l = format!("{} {} {}", r.outcome, r.id, r.path.as_deref().map(tilde).unwrap_or_default());
                        if let Some(w) = &r.reason {
                            l.push_str(&format!(": {w}"));
                        }
                        for n in &r.notes {
                            l.push_str(&format!("\n  {n}"));
                        }
                        for c in &r.checks {
                            l.push_str(&format!("\n  {}", sparekit_core::proof::en(c)));
                        }
                        l
                    })
                    .collect();
                text(t.join("\n"), bad)
            }
            Err(e) => text(e, true),
        }
    }

    /// Ask the user through the client. Ok(true) only on an explicit accept with confirm.
    fn elicit(&mut self, message: &str, verb: &str) -> Result<bool, String> {
        let id = format!("sparekit-{}", self.next_id);
        self.next_id += 1;
        send(&json!({
          "jsonrpc":"2.0","id":id,"method":"elicitation/create",
          "params":{
            "message": message,
            "requestedSchema":{"type":"object","properties":{
              "confirm":{"type":"boolean","title":format!("{verb} them"),"default":false}
            },"required":["confirm"]}
          }
        }));
        for line in self.lines.by_ref() {
            let line = line.map_err(|e| e.to_string())?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            if msg.get("method").is_some() {
                if let Some(other) = msg.get("id") {
                    send(&json!({"jsonrpc":"2.0","id":other,"error":{"code":-32000,"message":"busy: waiting for the user to confirm"}}));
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

/// Ask the user in a dialog of the system, which the agent can't answer. Ok(true) only on
/// `verb`.
fn system_dialog(message: &str, verb: &str) -> Result<bool, String> {
    let mut msg: String = message.chars().take(1800).collect();
    if msg.len() < message.len() {
        msg.push_str("\n…and more: see the sparekit page.");
    }
    if !cfg!(target_os = "macos") {
        // Whatever this system asks with, when a person sits at its screen.
        return sparekit_core::ask::system_question("sparekit", &msg, "Cancel", verb)
            .ok_or_else(|| "this client can't ask the user, and there's no system dialog here; use the sparekit CLI".to_string());
    }
    let out = std::process::Command::new("osascript")
        .args([
            "-e", "on run argv",
            "-e", "display dialog (item 1 of argv) with title \"sparekit\" buttons {\"Cancel\", (item 2 of argv)} default button \"Cancel\" cancel button \"Cancel\" with icon caution giving up after 300",
            "-e", "end run",
            "--", &msg, verb,
        ])
        .output()
        .map_err(|e| format!("can't show a dialog: {e}"))?;
    Ok(dialog_agreed(out.status.success(), &String::from_utf8_lossy(&out.stdout), verb))
}

fn dialog_agreed(ok: bool, stdout: &str, verb: &str) -> bool {
    ok && stdout.contains(&format!("button returned:{verb}")) && !stdout.contains("gave up:true")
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
        "{} worktree(s), {} other item(s). Removable: {} ({}{}). Kept: {} ({}).",
        r.worktrees.len(),
        r.items.len(),
        t.removable_count,
        human(t.removable_bytes),
        sparekit_core::frees_en(Some(t.removable_bytes), t.removable_frees_bytes),
        t.blocked_count,
        human(t.blocked_bytes)
    )];
    for w in &r.worktrees {
        let merged = match w.wt().merged {
            Some(true) => "merged".to_string(),
            Some(false) => format!("{} unmerged commit(s)", w.wt().ahead.unwrap_or(0)),
            None => "merge state unknown".into(),
        };
        let verdict = if w.removable {
            format!("removable{}", sparekit_core::frees_en(w.size_bytes, w.frees_bytes))
        } else {
            format!("kept: {}", w.why().join("; "))
        };
        out.push(format!(
            "{} {} {} [{}; {}] {}",
            w.id,
            w.size_bytes.map(human).unwrap_or_else(|| "-".into()),
            tilde(w.dir()),
            w.wt().branch.as_deref().unwrap_or("detached"),
            merged,
            verdict
        ));
    }
    for i in &r.items {
        let verdict = if i.removable {
            let loses: Vec<String> = i.loses.iter().map(fact_en).collect();
            format!("removable{}; loses {}", sparekit_core::frees_en(i.size_bytes, i.frees_bytes), loses.join("; "))
        } else {
            let why: Vec<String> = i.holdings.iter().map(fact_en).collect();
            format!("kept: {}", why.join("; "))
        };
        out.push(format!(
            "{} {} {}: {} — {}",
            i.id,
            i.size_bytes.map(human).unwrap_or_else(|| "-".into()),
            kind_en(&i.kind),
            i.name,
            verdict
        ));
    }
    if !r.processes.is_empty() {
        out.push("Forgotten processes (memory, not disk; `stop` takes these ids):".into());
    }
    for i in &r.processes {
        let verdict = if i.removable {
            "can be stopped".to_string()
        } else {
            format!("kept: {}", i.holdings.iter().map(fact_en).collect::<Vec<_>>().join("; "))
        };
        let mem = i.mem_bytes.map(human_mem).unwrap_or_else(|| "-".into());
        out.push(format!("{} {mem} {}: {}; {verdict}", i.id, kind_en(&i.kind), i.name));
    }
    out.extend(r.notes.iter().map(|n| format!("note: {n}")));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_an_explicit_remove_counts() {
        assert!(super::dialog_agreed(true, "button returned:Remove, gave up:false\n", "Remove"));
        assert!(!super::dialog_agreed(true, "button returned:, gave up:true\n", "Remove"));
        assert!(!super::dialog_agreed(false, "", "Remove"));
        assert!(!super::dialog_agreed(true, "button returned:Cancel, gave up:false\n", "Remove"));
    }

    /// Opens the real system dialog with a sample message; nothing is removed whatever the
    /// answer. Run by hand: `cargo test -p sparekit-mcp -- --ignored --nocapture system_dialog`.
    #[test]
    #[ignore = "opens a dialog and waits for a person"]
    fn system_dialog_by_hand() {
        let msg = "Remove 1 item(s)?\n\nTEST ONLY: nothing will be removed.\n\n~/code/demo/.claude/worktrees/example\nDeletes 1.2 GB:\n  - node_modules 1.1 GB: reinstalled by npm install\nKeeps: branch example with all its commits.";
        let r = super::system_dialog(msg, "Remove");
        println!("dialog answer: {r:?}");
        assert!(r.is_ok(), "{r:?}");
    }
}
