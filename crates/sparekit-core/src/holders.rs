//! Who depends on a folder: every agent, app and session that works in it or has it on
//! record, by name. Two agents often share one checkout, and one of them finishing says
//! nothing about the other: "Codex is done, Cursor still runs tests here". This is shown,
//! never decided by: the rules that keep or offer a folder are in `classify` and `caches`.

use crate::classify::Ctx;
use crate::model::Holder;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// Every process's parent and program, to name the app or agent a process belongs to.
#[derive(Default)]
pub struct Owners {
    table: HashMap<i32, (i32, String)>,
    /// Agents that run inside a runtime, which `table` knows only as `node`.
    scripts: HashMap<i32, &'static str>,
}

impl Owners {
    pub fn load() -> Self {
        let out = Command::new("ps").args(["-axo", "pid=,ppid=,comm="]).env("LC_ALL", "C").output();
        let mut all = Self::parse(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default());
        let out = Command::new("ps").args(["-axwwo", "pid=,command="]).env("LC_ALL", "C").output();
        all.read_scripts(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default());
        all
    }

    pub fn parse(text: &str) -> Self {
        let mut table = HashMap::new();
        for l in text.lines() {
            let mut it = l.trim_start().splitn(2, char::is_whitespace);
            let Some(pid) = it.next().and_then(|p| p.parse::<i32>().ok()) else { continue };
            let rest = it.next().unwrap_or("").trim_start();
            let mut it = rest.splitn(2, char::is_whitespace);
            let Some(ppid) = it.next().and_then(|p| p.parse::<i32>().ok()) else { continue };
            table.insert(pid, (ppid, it.next().unwrap_or("").trim().to_string()));
        }
        Self { table, ..Default::default() }
    }

    fn read_scripts(&mut self, text: &str) {
        for l in text.lines() {
            let Some((pid, cmd)) = l.trim_start().split_once(' ') else { continue };
            let Some((pid, (_, exe))) = pid.parse().ok().and_then(|p: i32| Some((p, self.table.get(&p)?))) else { continue };
            let args = cmd.trim_start();
            let args = args.strip_prefix(exe.as_str()).unwrap_or_else(|| args.split_once(' ').map_or("", |a| a.1));
            if let Some(a) = script_agent(exe, args.split_whitespace()) {
                self.scripts.insert(pid, a);
            }
        }
    }

    /// The agent or app `pid` runs under: itself or its nearest ancestor that is one.
    pub fn of(&self, pid: i32) -> Option<String> {
        let mut at = pid;
        for _ in 0..40 {
            let (ppid, comm) = self.table.get(&at)?;
            if let Some(n) = self.scripts.get(&at).map(|a| a.to_string()).or_else(|| name(comm)) {
                return Some(n);
            }
            if *ppid <= 1 {
                return None;
            }
            at = *ppid;
        }
        None
    }
}

/// A coding agent that runs as a command-line program, by the program's name.
pub fn cli_agent(comm: &str) -> Option<&'static str> {
    Some(match comm.rsplit('/').next().unwrap_or(comm) {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "gemini" => "Gemini CLI",
        "aider" => "Aider",
        "opencode" => "opencode",
        "amp" => "Amp",
        "cursor-agent" => "Cursor",
        "agy" => "Antigravity",
        "copilot" => "GitHub Copilot CLI",
        // What runs the agents of Antigravity's own window. Other editors have one of this name.
        n if n.starts_with("language_server") && comm.contains("/Antigravity") => "Antigravity",
        _ => return None,
    })
}

/// An agent that is a script: the process is `node` or `python`, and the agent's name is in
/// the first thing it was given to run.
fn script_agent<'a>(exe: &str, mut args: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let run = exe.rsplit('/').next().unwrap_or(exe);
    if !matches!(run, "node" | "bun" | "deno") && !run.to_lowercase().starts_with("python") {
        return None;
    }
    let script = args.find(|a| !a.starts_with('-'))?;
    // Cursor's command brings its own `node`, and runs an `index.js` beside it.
    if script.contains("/cursor-agent/versions/") {
        return Some("Cursor");
    }
    let package = |p: &str| script.contains(&format!("/node_modules/{p}/"));
    cli_agent(script).or_else(|| {
        [
            ("@google/gemini-cli", "Gemini CLI"),
            ("@openai/codex", "Codex"),
            ("@anthropic-ai/claude-code", "Claude Code"),
            ("@github/copilot", "GitHub Copilot CLI"),
            ("@sourcegraph/amp", "Amp"),
        ]
        .into_iter()
        .find(|(p, _)| package(p))
        .map(|x| x.1)
    })
}

/// The agent a process is, by its program or by the script it runs.
pub fn agent(exe: &str, args: &[String]) -> Option<&'static str> {
    cli_agent(exe).or_else(|| script_agent(exe, args.iter().map(String::as_str)))
}

/// Command-line agents by program name, then the app a program is inside.
fn name(comm: &str) -> Option<String> {
    let base = comm.rsplit('/').next().unwrap_or(comm);
    if let Some(a) = cli_agent(comm) {
        return Some(a.into());
    }
    if base == "tmux" || base == "tmux: server" {
        return Some("tmux".into());
    }
    // A name may carry arguments: what comes after an option isn't the program's path.
    let comm = comm.split(" -").next().unwrap_or(comm);
    // The outermost bundle: a helper inside "Cursor.app/…/Cursor Helper.app" is Cursor.
    let end = comm.find(".app/")?;
    let app = comm[..end].rsplit('/').next()?;
    Some(
        match app {
            "Visual Studio Code" => "VS Code",
            "Claude" => "Claude desktop app",
            // Its name since 2026-11-30.
            "Grok Build" => "Cursor",
            "iTerm" => "iTerm",
            x => x,
        }
        .to_string(),
    )
}

/// The checkout a path belongs to: the nearest folder above it with a `.git`.
pub fn checkout(p: &Path) -> Option<&Path> {
    p.ancestors().find(|a| a.join(".git").exists())
}

fn days_ago(secs: u64) -> u64 {
    crate::util::now_secs().saturating_sub(secs) / 86_400
}

/// Everyone with a claim on `dir`, working ones first.
pub fn of(ctx: &Ctx, owners: &Owners, dir: &Path) -> Vec<Holder> {
    let mut out: Vec<Holder> = Vec::new();
    let me = std::process::id() as i32;
    for c in ctx.hosts.claude_procs.iter().filter(|c| c.cwd.starts_with(dir)) {
        out.push(Holder {
            who: "Claude Code".into(),
            what: "session".into(),
            state: "working".into(),
            detail: c.name.clone(),
            pid: Some(c.pid),
            days: None,
            more: 0,
        });
    }
    if let Ok(procs) = &ctx.procs {
        for p in procs.iter().filter(|p| p.cwd.starts_with(dir) && p.pid != me) {
            if out.iter().any(|h| h.pid == Some(p.pid)) {
                continue;
            }
            let desktop = p.command.starts_with("disclaim");
            out.push(Holder {
                who: if desktop { "Claude desktop app".into() } else { owners.of(p.pid).unwrap_or_default() },
                what: "process".into(),
                state: "working".into(),
                detail: (!desktop).then(|| p.command.clone()),
                pid: Some(p.pid),
                days: None,
                more: 0,
            });
        }
    }
    for (path, lease) in ctx.hosts.leases.iter().filter(|(path, _)| path.starts_with(dir)) {
        let _ = path;
        let Some(s) = &lease.session else { continue };
        let days = s.last_activity_ms.map(|ms| days_ago(ms / 1000));
        out.push(Holder {
            who: "Claude desktop app".into(),
            what: "session".into(),
            state: record_state(s.archived, days),
            detail: s.title.clone(),
            pid: None,
            days,
            more: 0,
        });
    }
    for th in ctx.hosts.threads.iter().filter(|t| t.cwd.starts_with(dir)) {
        let days = th.updated_secs.map(days_ago);
        out.push(Holder {
            who: match th.agent {
                "codex" => "Codex",
                "cursor" => "Cursor",
                _ => "Antigravity",
            }
            .into(),
            what: "thread".into(),
            state: record_state(false, days),
            detail: (!th.title.is_empty()).then(|| th.title.clone()),
            pid: None,
            days,
            more: 0,
        });
    }
    // One line per app: an editor with forty helpers in a repo is one holder.
    let mut merged: Vec<Holder> = Vec::new();
    for h in out {
        match merged.iter_mut().find(|m| h.what == "process" && m.what == "process" && m.who == h.who) {
            Some(m) => m.more += 1,
            None => merged.push(h),
        }
    }
    let mut out = merged;
    // A record whose agent has a process here is that process's own: one line, not two.
    let working: Vec<String> = out.iter().filter(|h| h.state == "working").map(|h| h.who.clone()).collect();
    for h in out.iter_mut().filter(|h| h.pid.is_none() && h.state != "finished") {
        if working.contains(&h.who) {
            h.state = "working".into();
        }
    }
    let rank = |s: &str| match s {
        "working" => 0,
        "open" => 1,
        "quiet" => 2,
        _ => 3,
    };
    out.sort_by(|a, b| rank(&a.state).cmp(&rank(&b.state)).then(a.who.cmp(&b.who)).then(a.pid.cmp(&b.pid)));
    out
}

/// A session record with no process: open when it was active today, quiet after that,
/// finished when its owner archived it.
fn record_state(archived: bool, days: Option<u64>) -> String {
    match (archived, days) {
        (true, _) => "finished",
        (false, Some(0)) => "open",
        (false, _) => "quiet",
    }
    .into()
}

/// One holder in English, for `explain`.
pub fn en(h: &Holder) -> String {
    let who = if h.who.is_empty() { "a process".to_string() } else { h.who.clone() };
    let detail = h.detail.as_deref().unwrap_or("");
    let pid = h.pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
    let ago = match h.days {
        Some(0) => ", active today".to_string(),
        Some(d) => format!(", last active {d} day(s) ago"),
        None => String::new(),
    };
    match (h.what.as_str(), h.state.as_str()) {
        ("process", _) if h.more > 0 => format!("{who}: running {detail} and {} more here now{pid}", h.more),
        ("process", _) => format!("{who}: running {detail} here now{pid}"),
        ("session", "working") if h.pid.is_some() => format!("{who}: the session \"{detail}\" is running here now{pid}"),
        (what, "working") => format!("{who}: the {what} \"{detail}\" is at work here now{ago}"),
        (what, "finished") => format!("{who}: the {what} \"{detail}\" is archived{ago}"),
        (what, "open") => format!("{who}: the {what} \"{detail}\" is open{ago}"),
        (what, _) => format!("{who}: the {what} \"{detail}\" is open but quiet{ago}"),
    }
}

/// The one line that matters when agents share a folder: who is done, and who isn't.
pub fn mixed_en(hs: &[Holder]) -> Option<String> {
    let (busy, done) = split(hs)?;
    Some(format!("{} is done here, but {} is still at work in the same folder.", done.join(" and "), busy.join(" and ")))
}

/// (agents at work, agents that are quiet or finished), when there are both.
pub fn split(hs: &[Holder]) -> Option<(Vec<String>, Vec<String>)> {
    let mut busy: Vec<String> = Vec::new();
    let mut done: Vec<String> = Vec::new();
    for h in hs.iter().filter(|h| !h.who.is_empty()) {
        let list = if h.state == "working" || h.state == "open" { &mut busy } else { &mut done };
        if !list.contains(&h.who) {
            list.push(h.who.clone());
        }
    }
    done.retain(|d| !busy.contains(d));
    (!busy.is_empty() && !done.is_empty()).then_some((busy, done))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = "    1     0 /sbin/launchd
  200     1 /Applications/Cursor.app/Contents/MacOS/Cursor
  210   200 /Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)
  220   210 /bin/zsh
  230   220 cargo
  300     1 /System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal
  310   300 -zsh
  320   310 claude
  330   320 /bin/zsh
  340   330 node
  400     1 /usr/sbin/cron
  410   400 sleep
";

    #[test]
    fn a_process_is_named_by_the_nearest_agent_or_app_above_it() {
        let o = Owners::parse(PS);
        assert_eq!(o.of(230).as_deref(), Some("Cursor"), "through a helper with spaces in its name");
        assert_eq!(o.of(340).as_deref(), Some("Claude Code"), "the agent, not the terminal it runs in");
        assert_eq!(o.of(310).as_deref(), Some("Terminal"));
        assert_eq!(o.of(410), None, "nothing known above it");
        assert_eq!(o.of(999), None);
    }

    #[test]
    fn done_and_still_working_are_told_apart() {
        let h = |who: &str, state: &str| Holder { who: who.into(), what: "thread".into(), state: state.into(), detail: None, pid: None, days: Some(3), more: 0 };
        let hs = [h("Cursor", "working"), h("Codex", "quiet")];
        assert_eq!(mixed_en(&hs).unwrap(), "Codex is done here, but Cursor is still at work in the same folder.");
        assert!(mixed_en(&[h("Codex", "quiet")]).is_none());
        assert!(mixed_en(&[h("Codex", "quiet"), h("Codex", "working")]).is_none(), "one agent isn't two");
    }

    /// Gemini CLI and Aider run inside `node` and `python`, and Antigravity has programs of
    /// three kinds. A script that only mentions an agent isn't one.
    #[test]
    fn agents_are_known_by_program_and_by_script() {
        let a = |exe: &str, args: &str| agent(exe, &args.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(a("node", "--no-warnings /opt/homebrew/bin/gemini -m x"), Some("Gemini CLI"));
        assert_eq!(a("/usr/local/bin/node", "/x/node_modules/@google/gemini-cli/dist/index.js"), Some("Gemini CLI"));
        assert_eq!(a("/x/Python.app/Contents/MacOS/Python", "/x/bin/aider"), Some("Aider"));
        assert_eq!(a("/x/cursor-agent/versions/1/node", "--use-system-ca /x/cursor-agent/versions/1/index.js"), Some("Cursor"));
        assert_eq!(a("/Users/me/.local/bin/agy", ""), Some("Antigravity"));
        assert_eq!(a("/Applications/Antigravity.app/Contents/Resources/bin/language_server", "--x"), Some("Antigravity"));
        assert_eq!(a("/Applications/Other.app/Contents/Resources/bin/language_server", ""), None);
        assert_eq!(a("node", "server.js /opt/homebrew/bin/gemini"), None);
        assert_eq!(a("node", "/x/node_modules/vite/bin/vite.js"), None);
        assert_eq!(a("/usr/bin/tail", "/opt/homebrew/bin/gemini"), None);

        let mut o = Owners::parse("10 1 /Applications/iTerm.app/Contents/MacOS/iTerm2\n20 10 node\n30 20 /bin/zsh\n");
        o.read_scripts("   10 /Applications/iTerm.app/Contents/MacOS/iTerm2\n   20 node /opt/homebrew/bin/gemini\n   30 /bin/zsh -c x\n");
        assert_eq!(o.of(30).as_deref(), Some("Gemini CLI"));
        let o = Owners::parse("5 1 /Applications/Grok Build.app/Contents/MacOS/Cursor\n6 5 /bin/zsh\n");
        assert_eq!(o.of(6).as_deref(), Some("Cursor"));
    }
}
