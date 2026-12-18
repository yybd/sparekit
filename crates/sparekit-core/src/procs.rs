//! Processes nobody is using any more: emulators and simulators left running, and dev
//! servers, MCP servers and agents' shells whose starter has ended.
//!
//! Stopping one is a separate action from removing files: its own list, its own command
//! and its own confirmation. A process is asked to end (SIGTERM), never killed, and only
//! when it has run for a day, looks idle, and nothing that can't be checked is guessed.
//!
//! Command lines can hold passwords and keys, so none is ever saved or shown: only the
//! program's name, and the name of the script it runs.

use crate::config::Config;
use crate::items::fact_en;
use crate::memory::memory_now;
use crate::model::{Fact, Resource, ProcScope};
use crate::state::State;
use crate::util::{human_mem, id_for, iso, now_secs, parse_iso};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
struct P {
    pid: i32,
    ppid: i32,
    uid: u32,
    /// `ps`'s start time. With the pid it names one process for good.
    start: String,
    elapsed: u64,
    cpu: f64,
    /// Processor time it has used since it started, in seconds.
    cpu_secs: f64,
    tty: bool,
    /// Where the program is, or the first word of the name it gave itself. Never its
    /// arguments: see `util::program_path`.
    exe: String,
    args: Vec<String>,
}

/// One TCP socket: (pid, "from->to" or "addr:port", is it connected).
type Tcp = (i32, String, bool);

struct Snapshot {
    uid: u32,
    me: i32,
    procs: Vec<P>,
    tcp: Result<Vec<Tcp>, String>,
    /// Pids launchd runs as services or apps.
    launchd: Result<HashSet<i32>, String>,
}

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

// ---------- reading the machine ----------

fn ps() -> Result<Vec<P>, String> {
    let names = crate::platform::ps("pid=,comm=")?;
    let names: HashMap<i32, &str> = names
        .lines()
        .filter_map(|l| l.trim_start().split_once(' '))
        .filter_map(|(p, n)| Some((p.parse().ok()?, crate::util::program_path(n))))
        .collect();
    let all = crate::platform::ps("pid=,ppid=,uid=,stat=,pcpu=,time=,tty=,etime=,lstart=,command=")?;
    let v: Vec<P> = all.lines().filter_map(|l| parse_ps(l, &names)).collect();
    if v.is_empty() {
        return Err("ps gave nothing".into());
    }
    Ok(v)
}

fn parse_ps(line: &str, names: &HashMap<i32, &str>) -> Option<P> {
    let mut rest = line;
    let mut word = || {
        rest = rest.trim_start();
        let end = rest.find(' ').unwrap_or(rest.len());
        let (w, r) = rest.split_at(end);
        rest = r;
        w
    };
    let pid: i32 = word().parse().ok()?;
    let ppid = word().parse().ok()?;
    let uid = word().parse().ok()?;
    if word().starts_with('Z') {
        return None; // Already ended, waiting for its parent to notice.
    }
    let cpu = word().parse().ok()?;
    let cpu_secs = cpu_time(word())?;
    let tty = !word().starts_with('?');
    let elapsed = etime(word())?;
    let start = (0..5).map(|_| word()).collect::<Vec<_>>().join(" ");
    let cmd = rest.trim();
    let exe = names.get(&pid).copied().unwrap_or("").to_string();
    // The path may hold spaces, so it is cut off whole rather than split.
    let args = match cmd.strip_prefix(exe.as_str()) {
        Some(a) if exe.starts_with('/') => a,
        _ => cmd.split_once(' ').map(|(_, a)| a).unwrap_or(""),
    };
    let args = args.split_whitespace().map(str::to_string).collect();
    Some(P { pid, ppid, uid, start, elapsed, cpu, cpu_secs, tty, exe, args })
}

/// `ps`'s processor time: `m:ss.ss`, the minutes without a limit.
fn cpu_time(s: &str) -> Option<f64> {
    s.split(':').try_fold(0.0, |n, p| Some(n * 60.0 + p.parse::<f64>().ok()?))
}

/// `[[dd-]hh:]mm:ss` in seconds.
fn etime(s: &str) -> Option<u64> {
    let (days, hms) = s.split_once('-').unwrap_or(("0", s));
    let mut n = 0u64;
    for p in hms.split(':') {
        n = n * 60 + p.parse::<u64>().ok()?;
    }
    Some(days.parse::<u64>().ok()? * 86_400 + n)
}

fn tcp() -> Result<Vec<Tcp>, String> {
    let out = crate::platform::listening()?;
    let v = parse_tcp(&out);
    // Something always listens on a Mac: nothing at all means lsof couldn't look.
    if v.is_empty() {
        return Err("lsof gave nothing".into());
    }
    Ok(v)
}

fn parse_tcp(out: &str) -> Vec<Tcp> {
    let (mut pid, mut name, mut v) = (0, String::new(), vec![]);
    for l in out.lines() {
        if let Some(p) = l.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(n) = l.strip_prefix('n') {
            name = n.to_string();
        } else if let Some(st) = l.strip_prefix("TST=") {
            match st {
                "LISTEN" => v.push((pid, name.clone(), false)),
                "ESTABLISHED" => v.push((pid, name.clone(), true)),
                _ => {}
            }
        }
    }
    v
}

fn launchd() -> Result<HashSet<i32>, String> {
    let out = crate::platform::services()?;
    let v: HashSet<i32> = out.lines().filter_map(|l| l.split('\t').next()?.parse().ok()).collect();
    if v.is_empty() {
        return Err("launchctl gave nothing".into());
    }
    Ok(v)
}

fn snapshot() -> Result<Snapshot, String> {
    Ok(Snapshot {
        uid: crate::platform::uid(),
        me: std::process::id() as i32,
        procs: ps()?,
        tcp: tcp(),
        launchd: launchd(),
    })
}

use crate::platform::{memory, Mem};

// ---------- what each process is ----------

const RUNTIMES: &[&str] = &["node", "npm", "npx", "pnpm", "yarn", "bun", "deno", "ruby", "uv", "uvx"];
const DEV_TOOLS: &[&str] = &[
    "vite", "next", "astro", "webpack", "webpack-dev-server", "nuxt", "nuxi", "remix", "expo", "metro",
    "react-native", "parcel", "nodemon", "turbo", "ng", "serve", "http-server", "live-server", "storybook",
    "wrangler", "eleventy", "gatsby", "esbuild", "http.server", "flask", "uvicorn", "rails", "puma",
];
/// Servers people also run for themselves and leave on: idle isn't forgotten.
const OWN_SERVERS: &[&str] = &["http.server", "flask", "uvicorn", "rails", "puma", "serve", "http-server", "start", "preview"];
const DEV_SCRIPTS: &[&str] = &["dev", "start", "serve", "watch", "preview", "storybook"];

fn base(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

fn program(p: &P) -> &str {
    if p.exe.starts_with('/') { base(&p.exe) } else { p.exe.split_whitespace().next().unwrap_or("") }
}

/// A word that is safe to show: a path or a name, not something that may be a secret.
fn plain(s: &str) -> bool {
    !s.is_empty() && s.len() < 300 && s.chars().all(|c| c.is_alphanumeric() || "@._/-+ ".contains(c))
}

/// The first three different program names, without shells. Names only: see `program`.
fn shown_names<'a>(procs: impl Iterator<Item = &'a P>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in procs.map(|p| base(program(p))).filter(|n| plain(n)) {
        let shell = matches!(n, "zsh" | "bash" | "sh" | "-zsh" | "-bash" | "fish" | "caffeinate");
        if !shell && out.len() < 3 && !out.iter().any(|o| o == n) {
            out.push(n.into());
        }
    }
    out
}

/// The script a runtime was given: its first word that isn't an option. None for code
/// passed on the command line.
fn script(p: &P) -> Option<&str> {
    for (i, a) in p.args.iter().enumerate() {
        match a.as_str() {
            "-e" | "-c" | "-p" | "--eval" | "--print" => return None,
            "-m" => return p.args.get(i + 1).map(String::as_str).filter(|s| plain(s)),
            a if a.starts_with('-') => {}
            a => return Some(a).filter(|s| plain(s)),
        }
    }
    None
}

/// (kind, name) of a process worth showing once its starter has ended.
fn leftover(p: &P) -> Option<(&'static str, String)> {
    let prog = program(p);
    if matches!(prog, "zsh" | "bash" | "sh" | "-zsh" | "-bash")
        && p.args.iter().any(|a| a.contains("/.claude/shell-snapshots/"))
    {
        return Some(("proc-shell", "Claude Code".into()));
    }
    if prog == "java" {
        // Gradle's and Kotlin's daemons always outlive what started them, and end by
        // themselves when idle.
        return None;
    }
    let is_mcp = |s: &str| s.split(['-', '_', '.', '@']).any(|w| w == "mcp");
    if is_mcp(prog) && plain(prog) {
        return Some(("proc-mcp", prog.into()));
    }
    if DEV_TOOLS.contains(&prog) || prog == "next-server" {
        return Some(("proc-dev", prog.into()));
    }
    let python = prog.to_lowercase().starts_with("python");
    if !RUNTIMES.contains(&prog) && !python {
        return None;
    }
    let s = script(p)?;
    if let Some(part) = s.split('/').rev().find(|c| is_mcp(c)) {
        return Some(("proc-mcp", part.into()));
    }
    let after = |w: &str| p.args.iter().skip_while(|a| *a != w).nth(1).map(String::as_str).filter(|x| plain(x));
    let name = base(s);
    let stem = name.trim_end_matches(".js").trim_end_matches(".mjs").trim_end_matches(".cjs");
    if matches!(s, "run" | "exec") {
        let what = after(s)?;
        let w = base(what);
        if is_mcp(w) {
            return Some(("proc-mcp", w.into()));
        }
        let dev = DEV_TOOLS.contains(&w) || DEV_SCRIPTS.iter().any(|d| w == *d || w.starts_with(&format!("{d}:")));
        return dev.then(|| ("proc-dev", format!("{prog} {s} {w}")));
    }
    if DEV_TOOLS.contains(&stem) {
        return Some(("proc-dev", stem.into()));
    }
    if matches!(prog, "npm" | "pnpm" | "yarn" | "bun") && DEV_SCRIPTS.contains(&s) {
        return Some(("proc-dev", format!("{prog} {s}")));
    }
    if python && name == "manage.py" && after(s) == Some("runserver") {
        return Some(("proc-dev", "manage.py runserver".into()));
    }
    // Vite, Next and the like are often started by their file inside node_modules.
    let tool = s.split("/node_modules/").nth(1)?.split('/').next()?;
    DEV_TOOLS.contains(&tool).then(|| ("proc-dev", tool.to_string()))
}

fn emulator(p: &P) -> Option<String> {
    if !program(p).starts_with("qemu-system-") {
        return None;
    }
    let i = p.args.iter().position(|a| a == "-avd")?;
    p.args.get(i + 1).filter(|s| plain(s)).cloned()
}

/// The process and everything started under it.
fn tree(procs: &[P], root: i32) -> Vec<&P> {
    let mut out: Vec<&P> = procs.iter().filter(|p| p.pid == root).collect();
    let mut i = 0;
    while i < out.len() {
        let pid = out[i].pid;
        for c in procs.iter().filter(|p| p.ppid == pid) {
            if !out.iter().any(|o| o.pid == c.pid) {
                out.push(c);
            }
        }
        i += 1;
    }
    out
}

/// Every agent session that is running, with the memory it and what it started hold.
/// A session isn't a forgotten process: it is offered for stopping only when `keeps` finds
/// nothing, and only a person can ask for it (`stop_run`).
pub fn sessions(cfg: &Config) -> Vec<crate::model::AgentSession> {
    if !cfg.processes {
        return vec![];
    }
    let Ok(procs) = ps() else { return vec![] };
    let named = crate::hosts::load(cfg).claude_procs;
    let claims = crate::claims::load(cfg);
    let dirs = if cfg.measure_size { crate::hosts::cwd_processes().unwrap_or_default() } else { vec![] };
    let open = crate::holders::open_sessions(cfg).unwrap_or_default();
    let by_pid: HashMap<i32, &P> = procs.iter().map(|p| (p.pid, p)).collect();
    let uid = crate::platform::uid();
    let agent_of = |p: &P| -> Option<&'static str> {
        if named.iter().any(|c| c.pid == p.pid) {
            return Some("Claude Code");
        }
        crate::holders::agent(&p.exe, &p.args)
    };
    let mut out = Vec::new();
    for p in procs.iter().filter(|p| p.uid == uid) {
        let Some(agent) = agent_of(p) else { continue };
        // A session an agent started inside its own session is part of that one.
        let mut up = p.ppid;
        let mut inner = false;
        for _ in 0..40 {
            let Some(parent) = by_pid.get(&up) else { break };
            if agent_of(parent) == Some(agent) {
                inner = true;
                break;
            }
            up = parent.ppid;
        }
        if inner {
            continue;
        }
        let all = tree(&procs, p.pid);
        let mut kids: Vec<(u64, &P)> =
            all.iter().filter(|c| c.pid != p.pid && agent_of(c).is_none()).map(|c| (memory(c.pid).ram, *c)).collect();
        kids.sort_by(|a, b| b.0.cmp(&a.0));
        let running = shown_names(kids.into_iter().map(|k| k.1));
        let cwd = named
            .iter()
            .find(|c| c.pid == p.pid)
            .map(|c| c.cwd.clone())
            .or_else(|| dirs.iter().find(|d| d.pid == p.pid).map(|d| d.cwd.clone()))
            // An app's own folder isn't a project someone works on.
            .filter(|c| c != Path::new("/") && !c.starts_with("/Applications"));
        let record = named.iter().find(|c| c.pid == p.pid);
        let sid = record.and_then(|c| c.session_id.as_deref()).unwrap_or_default();
        let back = Back { saved: conversation_saved(cfg, sid), in_app: open.contains(sid) };
        let me = std::process::id() as i32;
        let (mut blockers, quiet_secs) = keeps(agent, record, p, &all, back, now_secs(), cfg.session_quiet_hours, me);
        if let Some(k) = cwd.as_deref().and_then(|c| crate::settings::kept(cfg, c)) {
            blockers.push(Fact::new("kept_by_you", &[("path", crate::util::tilde(k))]));
        }
        blockers.extend(cwd.as_deref().and_then(|c| claims.on(c)));
        let quiet = quiet_secs.map(|q| match q / 3600 {
            h if h < 48 => Fact::new("session_quiet", &[("hours", h.to_string())]),
            h => Fact::new("session_quiet_days", &[("days", (h / 24).to_string())]),
        });
        let mem: Mem = all.iter().map(|c| memory(c.pid)).sum();
        out.push(Resource {
            id: id_for(Path::new(&format!("proc-session:{}:{}", p.pid, p.start))),
            kind: "proc-session".into(),
            name: named.iter().find(|c| c.pid == p.pid).and_then(|c| c.name.clone()).unwrap_or_else(|| agent.to_string()),
            key: p.pid.to_string(),
            mem_bytes: Some(mem.ram),
            swap_bytes: Some(mem.swapped),
            removable: blockers.is_empty(),
            blockers,
            facts: quiet.into_iter().chain(cwd.iter().map(|c| Fact::new("proc_cwd", &[("path", c.to_string_lossy().into_owned())]))).collect(),
            loses: vec![Fact::new("session_loses", &[])],
            comes_back: Fact::new("cb_session", &[]),
            method: crate::model::Method::Terminate,
            fingerprint: format!("{}|{}", p.pid, p.start),
            session: Some(crate::model::SessionParts {
                agent: agent.into(),
                pid: p.pid,
                cwd,
                processes: all.len(),
                running,
                elapsed_secs: p.elapsed,
                quiet_secs,
            }),
            ..Default::default()
        });
    }
    out.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes));
    out
}

/// Is the conversation on disk, where the agent reads it from to go on with it?
fn conversation_saved(cfg: &Config, id: &str) -> bool {
    if id.is_empty() || id.contains('/') || id.contains("..") {
        return false;
    }
    let Some(dir) = cfg.claude_sessions_dir.as_ref().and_then(|d| d.parent()) else { return false };
    let Ok(all) = std::fs::read_dir(dir.join("projects")) else { return false };
    all.flatten().any(|e| std::fs::metadata(e.path().join(format!("{id}.jsonl"))).is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// What it takes for a session to go on after a stop.
#[derive(Clone, Copy)]
struct Back {
    /// Its conversation is on disk.
    saved: bool,
    /// The Claude app has it as an open session, and starts it again when it is written to.
    in_app: bool,
}

/// What a session starts for itself (its MCP servers) starts with it. This much later, it is
/// something it was asked to run.
const WITH_IT: u64 = 180;

/// Something the session was asked to run, as far as can be told: a command of its shell
/// tool, a dev server, or anything that began well after it and isn't an MCP server.
fn asked_to_run(root: &P, c: &P) -> bool {
    if c.args.iter().any(|a| a.contains("/shell-snapshots/")) {
        return true;
    }
    // Another agent it was told to run, however early.
    if crate::holders::agent(&c.exe, &c.args).is_some_and(|a| a != "Claude Code") {
        return true;
    }
    // Claude Code's own look at a repo's history, which it runs with this and a user doesn't.
    if c.args.iter().any(|a| a.contains("protocol.ext.allow=never")) {
        return false;
    }
    match leftover(c).map(|l| l.0) {
        Some("proc-mcp") => false,
        Some("proc-dev") => true,
        _ => root.elapsed.saturating_sub(c.elapsed) > WITH_IT,
    }
}

/// Why a session can't be stopped here, and how long it has been quiet. Only what its own
/// record says counts as quiet: an agent that keeps no such record is shown and no more.
#[allow(clippy::too_many_arguments)]
fn keeps(
    agent: &str,
    record: Option<&crate::hosts::ClaudeProc>,
    root: &P,
    all: &[&P],
    back: Back,
    now: u64,
    limit: u64,
    me: i32,
) -> (Vec<Fact>, Option<u64>) {
    let unknown = || (vec![Fact::new("session_no_record", &[("agent", agent.into())])], None);
    // The record's pid may have gone to another program since.
    let same = |c: &&crate::hosts::ClaudeProc| {
        crate::holders::cli_agent(&root.exe) == Some(agent)
            && c.started.is_some_and(|s| s.abs_diff(now.saturating_sub(root.elapsed)) <= WITH_IT)
    };
    let Some((c, status, since)) = record.filter(same).and_then(|c| Some((c, c.status.as_deref()?, c.status_since?))) else {
        return unknown();
    };
    let mut no = Vec::new();
    let quiet = now.saturating_sub(since);
    if all.iter().any(|x| x.pid == me) {
        no.push(f("proc_self"));
    }
    if status != "idle" {
        no.push(f("session_busy"));
        return (no, None);
    }
    if quiet < limit.saturating_mul(3600) {
        no.push(Fact::new("session_recent", &[("hours", (quiet / 3600).to_string()), ("limit", limit.to_string())]));
    }
    let run: Vec<&P> = all.iter().filter(|c| c.pid != root.pid && asked_to_run(root, c)).copied().collect();
    if !run.is_empty() {
        let mut names = shown_names(run.iter().copied());
        if names.is_empty() {
            names = run.iter().take(3).map(|c| program(c).to_string()).collect();
        }
        no.push(Fact::new("session_running", &[("names", names.join(", "))]));
    }
    let cpu: f64 = all.iter().map(|x| x.cpu).sum();
    if cpu >= BUSY {
        no.push(Fact::new("proc_busy", &[("cpu", format!("{cpu:.0}"))]));
    }
    if !back.in_app || c.entrypoint.as_deref() != Some("claude-desktop") {
        no.push(f("session_elsewhere"));
    }
    if !back.saved {
        no.push(f("session_unsaved"));
    }
    (no, Some(quiet))
}

/// The facts this provider answers each question with. It says no other: a test build stops on one.
pub const ANSWERS: &[(&str, &[&str])] = &[
    ("use", &["proc_agent_inside", "proc_busy", "proc_connected", "proc_net_unknown", "proc_self", "proc_tests", "proc_tty", "proc_window", "session_busy", "session_running"]),
    ("recent", &["proc_age_unknown", "proc_young", "session_recent"]),
    ("made_by", &["proc_launchd_unknown", "proc_parent", "proc_server_yours", "session_elsewhere", "session_no_record", "session_unsaved"]),
];

/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[
    ("cb_proc", "the command that started it"),
    ("cb_proc_device", "starting it again from Android Studio or Xcode"),
    ("cb_session", "a message to the same session in the Claude app"),
    ("proc_age_unknown", "couldn't tell how long it has been running"),
    ("proc_agent_inside", "{command} (pid {pid}) is running under it"),
    ("proc_busy", "it is working now ({cpu}% CPU)"),
    ("proc_connected", "{n} open network connection(s)"),
    ("proc_count", "pid {pid}, {n} process(es) in all"),
    ("proc_device_state", "what its open apps haven't saved; the device and its data stay"),
    ("proc_launchd_unknown", "couldn't check whether the system runs it as a service"),
    ("proc_net_unknown", "couldn't check whether anything is connected to it"),
    ("proc_orphan", "what started it has ended"),
    ("proc_parent", "what started it is still running"),
    ("proc_ports", "listens on port {ports}"),
    ("proc_running", "running in it: {names}"),
    ("proc_self", "sparekit itself is running under it"),
    ("proc_server_yours", "a server people also start for themselves and leave on; only you know if it is still needed"),
    ("proc_state", "what it holds in memory; files on disk stay"),
    ("proc_tests", "Xcode is building or running tests"),
    ("proc_tty", "it belongs to an open terminal"),
    ("proc_window", "its window is open"),
    ("proc_young", "running for {hours} hour(s); anything under {limit} hours is kept"),
    ("session_busy", "it is working now, or waiting for an answer"),
    ("session_elsewhere", "it isn't an open session of the Claude app: close it where it was opened"),
    ("session_loses", "timers and watches it set, and remote control until it is opened again; the conversation and the files stay"),
    ("session_no_record", "{agent} keeps no record of when it last worked, so it is shown only"),
    ("session_quiet", "quiet for {hours} hours"),
    ("session_quiet_days", "quiet for {days} days"),
    ("session_recent", "quiet for {hours} hour(s); it can be stopped after {limit} hours"),
    ("session_running", "something it was asked to run is still running: {names}"),
    ("session_unsaved", "its conversation wasn't found on disk, so it might not come back"),
];

/// Emulators, simulators and servers left running. Their memory, not disk: each is stopped,
/// never removed.
pub const PROVIDER: crate::provider::Provider = crate::provider::Provider {
    id: "processes",
    kinds: &[
        crate::provider::stop("proc-emulator", "Android emulator"),
        crate::provider::stop("proc-simulator", "iOS simulator"),
        crate::provider::stop("proc-dev", "dev server"),
        crate::provider::stop("proc-mcp", "MCP server"),
        crate::provider::stop("proc-shell", "agent's shell"),
        crate::provider::stop("proc-session", "agent session"),
    ],
    words: WORDS,
    answers: ANSWERS,
    needs: &[],
    on: |cfg| cfg.processes,
    discover: |look| {
        let mut scope = ProcScope::default();
        let found = discover(look.cfg, &mut scope).into_iter().map(|it| (it, None)).collect();
        look.processes = scope;
        found
    },
    find: |cfg, old| discover(cfg, &mut ProcScope::default()).into_iter().find(|i| i.same(old)),
};

/// Above this share of a processor, a process is doing something.
const BUSY: f64 = 2.0;
/// An emulator runs a whole system: it is never quite still.
const EMULATOR_BUSY: f64 = 10.0;

/// The network connections of a process tree to anything outside it. `adb` connects to every
/// emulator by itself, so for an emulator it doesn't count as someone using it.
fn outside_connections(t: &[Tcp], all: &[&P], procs: &[P], emulator: bool) -> usize {
    let mine: HashSet<&str> =
        t.iter().filter(|c| c.2 && all.iter().any(|x| x.pid == c.0)).map(|c| c.1.as_str()).collect();
    let adb = |name: &str| {
        emulator && t.iter().any(|c| c.2 && c.1 == name && procs.iter().any(|p| p.pid == c.0 && program(p) == "adb"))
    };
    // Its own parts talking to each other don't count either.
    mine.iter()
        .filter(|c| !c.split_once("->").is_some_and(|(a, b)| {
            let back = format!("{b}->{a}");
            mine.contains(back.as_str()) || adb(&back)
        }))
        .count()
}

/// Every candidate with what keeps it, from a snapshot alone.
fn judge(s: &Snapshot, min_hours: u64) -> Vec<Resource> {
    let mut out = Vec::new();
    for p in s.procs.iter().filter(|p| p.uid == s.uid && p.pid > 1) {
        let (kind, name) = if let Some(avd) = emulator(p) {
            ("proc-emulator", avd)
        } else if p.ppid == 1
            && !s.launchd.as_ref().is_ok_and(|l| l.contains(&p.pid))
            && !["/Applications/", "/System/", "/usr/libexec/", "/Library/"].iter().any(|d| p.exe.starts_with(d))
        {
            match leftover(p) {
                Some(x) => x,
                None => continue,
            }
        } else {
            continue;
        };
        let all = tree(&s.procs, p.pid);
        let name_of = name.clone();
        let mut it = Resource {
            id: id_for(Path::new(&format!("{kind}:{}:{}", p.pid, p.start))),
            kind: kind.into(),
            key: p.pid.to_string(),
            name,
            method: crate::model::Method::Terminate,
            fingerprint: format!("{}|{}", p.pid, p.start),
            ..Default::default()
        };
        let mut no = |b: Fact| it.blockers.push(b);
        if all.iter().any(|x| x.pid == s.me) {
            no(f("proc_self"));
        }
        if let Some((x, agent)) = all.iter().find_map(|x| Some((x, crate::holders::agent(&x.exe, &x.args)?))) {
            let command = if RUNTIMES.contains(&program(x)) { agent } else { program(x) };
            no(Fact::new("proc_agent_inside", &[("command", command.into()), ("pid", x.pid.to_string())]));
        }
        let hours = p.elapsed / 3600;
        if hours < min_hours {
            no(Fact::new("proc_young", &[("hours", hours.to_string()), ("limit", min_hours.to_string())]));
        }
        let emulator = kind == "proc-emulator";
        if emulator {
            // Android Studio shows an emulator started with `-qt-hide-window` inside its own
            // window, so that one counts as hidden only once Studio is gone.
            let has = |o: &str| p.args.iter().any(|a| a == o);
            if !(has("-no-window") || (has("-qt-hide-window") && p.ppid == 1)) {
                no(f("proc_window"));
            } else if p.ppid != 1 {
                no(f("proc_parent"));
            }
        } else {
            if s.launchd.is_err() {
                no(f("proc_launchd_unknown"));
            }
            if all.iter().any(|x| x.tty) {
                no(f("proc_tty"));
            }
            if it_is_own_server(&name_of) {
                no(f("proc_server_yours"));
            }
        }
        match &s.tcp {
            Err(_) => no(f("proc_net_unknown")),
            Ok(t) => {
                let n = outside_connections(t, &all, &s.procs, emulator);
                if n > 0 {
                    no(Fact::new("proc_connected", &[("n", n.to_string())]));
                }
            }
        }
        let cpu: f64 = all.iter().map(|x| x.cpu).sum();
        if cpu >= if emulator { EMULATOR_BUSY } else { BUSY } {
            no(Fact::new("proc_busy", &[("cpu", format!("{cpu:.0}"))]));
        }
        it.cpu_secs = Some(all.iter().map(|x| x.cpu_secs).sum());
        if !emulator {
            it.facts.push(f("proc_orphan"));
        }
        if kind == "proc-shell" {
            let inner: BTreeSet<&str> = all.iter().skip(1).map(|x| program(x)).filter(|n| plain(n)).collect();
            if !inner.is_empty() {
                let names: Vec<&str> = inner.into_iter().take(5).collect();
                it.facts.push(Fact::new("proc_running", &[("names", names.join(", "))]));
            }
        }
        if let Ok(t) = &s.tcp {
            let ports: BTreeSet<u32> = t
                .iter()
                .filter(|c| !c.2 && all.iter().any(|x| x.pid == c.0))
                .filter_map(|c| c.1.rsplit(':').next()?.parse().ok())
                .collect();
            if !ports.is_empty() && kind != "proc-emulator" {
                let list: Vec<String> = ports.iter().map(u32::to_string).collect();
                it.facts.push(Fact::new("proc_ports", &[("ports", list.join(", "))]));
            }
        }
        it.facts.push(Fact::new("proc_count", &[("pid", p.pid.to_string()), ("n", all.len().to_string())]));
        describe(&mut it);
        it.last_used = Some(now_secs().saturating_sub(p.elapsed));
        out.push(it);
    }
    out
}

fn it_is_own_server(name: &str) -> bool {
    name.split(' ').next_back().is_some_and(|w| OWN_SERVERS.contains(&w))
}

/// Whether it did real work between two looks: more processor time than an idle program
/// needs. A single look can fall between two bursts.
fn worked(old: &Resource, new: &Resource, secs: u64) -> bool {
    let idle = if new.kind == "proc-emulator" { EMULATOR_BUSY } else { 0.5 } / 100.0;
    match (old.cpu_secs, new.cpu_secs) {
        (Some(a), Some(b)) => b - a > 1.0 + secs as f64 * idle,
        _ => new.cpu_secs.is_some(), // A scan from before this was measured.
    }
}

fn describe(it: &mut Resource) {
    let device = matches!(it.kind.as_str(), "proc-emulator" | "proc-simulator");
    it.loses.push(f(if device { "proc_device_state" } else { "proc_state" }));
    it.comes_back = f(if device { "cb_proc_device" } else { "cb_proc" });
    it.removable = it.blockers.is_empty();
}

/// Booted simulators, and what keeps each.
fn simulators(list: &Value, procs: &[P], now: u64, min_hours: u64) -> Vec<(Resource, Vec<i32>)> {
    let window = procs.iter().any(|p| p.exe.ends_with("/Simulator.app/Contents/MacOS/Simulator"));
    let tests = procs.iter().any(|p| matches!(program(p), "xcodebuild" | "xctest"));
    let mut out = Vec::new();
    for d in list.get("devices").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
        for d in d.as_array().into_iter().flatten() {
            let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("");
            if s("state") != "Booted" || s("udid").is_empty() {
                continue;
            }
            // simctl doesn't give the time for a running simulator, but its first process does.
            let root = procs.iter().find(|p| program(p) == "launchd_sim" && p.args.iter().any(|a| a.contains(s("udid"))));
            let booted = parse_iso(s("lastBootedAt")).max(root.map(|r| now.saturating_sub(r.elapsed)));
            // Seconds differ between two looks, so the identity is the process itself.
            let boot = root.map(|r| format!("{}|{}", r.pid, r.start)).unwrap_or_else(|| s("lastBootedAt").into());
            let mut it = Resource {
                id: id_for(Path::new(&format!("proc-simulator:{}:{boot}", s("udid")))),
                kind: "proc-simulator".into(),
                key: s("udid").into(),
                name: s("name").into(),
                method: crate::model::Method::SimctlShutdown,
                fingerprint: boot,
                last_used: booted,
                ..Default::default()
            };
            match booted {
                None => it.blockers.push(f("proc_age_unknown")),
                Some(b) => {
                    let h = now.saturating_sub(b) / 3600;
                    if h < min_hours {
                        it.blockers.push(Fact::new("proc_young", &[("hours", h.to_string()), ("limit", min_hours.to_string())]));
                    }
                }
            }
            if window {
                it.blockers.push(f("proc_window"));
            }
            if tests {
                it.blockers.push(f("proc_tests"));
            }
            describe(&mut it);
            let pids = root.map(|r| tree(procs, r.pid).iter().map(|p| p.pid).collect()).unwrap_or_default();
            out.push((it, pids));
        }
    }
    out
}

/// The candidates as they are now.
pub fn discover(cfg: &Config, scope: &mut ProcScope) -> Vec<Resource> {
    scope.state = "off".into();
    if !cfg.processes {
        return vec![];
    }
    let Ok(s) = snapshot() else {
        scope.state = "unreadable".into();
        return vec![];
    };
    scope.state = "read".into();
    scope.checked = s.procs.len();
    scope.network_checked = s.tcp.is_ok();
    scope.services_checked = s.launchd.is_ok();
    scope.min_hours = cfg.min_process_hours;
    let now = memory_now().unwrap_or_default();
    (scope.memory_bytes, scope.swap_used_bytes) = (now.total_bytes, now.swap_used_bytes);

    let mut out = judge(&s, cfg.min_process_hours);
    if cfg.measure_size {
        let dirs = crate::hosts::cwd_processes().unwrap_or_default();
        for it in &mut out {
            let pid: i32 = it.key.parse().unwrap_or(0);
            let m: Mem = tree(&s.procs, pid).iter().map(|p| memory(p.pid)).sum();
            (it.mem_bytes, it.swap_bytes) = (Some(m.ram), Some(m.swapped));
            if let Some(d) = dirs.iter().find(|d| d.pid == pid).filter(|d| d.cwd != Path::new("/")) {
                it.facts.insert(0, Fact::new("proc_cwd", &[("path", d.cwd.to_string_lossy().into_owned())]));
            }
        }
    }
    if let Some((prog, pre)) = cfg.simctl.as_ref().and_then(|c| c.split_first()) {
        let list = Command::new(prog).args(pre).args(["list", "devices", "booted", "-j"]).output();
        if let Some(v) = list.ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()) {
            for (mut it, pids) in simulators(&v, &s.procs, now_secs(), cfg.min_process_hours) {
                if cfg.measure_size {
                    let m: Mem = pids.into_iter().map(memory).sum();
                    (it.mem_bytes, it.swap_bytes) = (Some(m.ram), Some(m.swapped));
                }
                out.push(it);
            }
        }
    }
    out.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes).then(a.name.cmp(&b.name)));
    out
}

// ---------- stopping ----------

#[derive(Clone, Debug, Serialize)]
pub struct StopResult {
    pub id: String,
    pub name: String,
    /// stopped, would-stop (dry run), refused or failed.
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What keeps it, as data, when that is the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub because: Vec<crate::model::Fact>,
    /// What it held in RAM: measured right before it was asked to end when it was stopped,
    /// and at the scan otherwise. What stopping it gave back, at most.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mem_bytes: Option<u64>,
    /// The rest of its memory, compressed or in swap, measured with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap_bytes: Option<u64>,
    /// What a dry run saw, to hand back to `stop_approved`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// Stop processes by id from the last scan. Each is judged again right before, and must be
/// the same process, still with nothing that keeps it.
pub fn stop(cfg: &Config, ids: &[String], dry_run: bool, via: &str) -> Result<Vec<StopResult>, String> {
    let ids: Vec<(String, Option<String>)> = ids.iter().map(|i| (i.clone(), None)).collect();
    stop_run(cfg, &ids, dry_run, via)
}

/// Stop what the user was asked about: each id with the token its dry run gave. A process
/// that isn't what they were shown any more (another scan ran, it got busy) is left running.
pub fn stop_approved(cfg: &Config, approved: &[(String, String)], via: &str) -> Result<Vec<StopResult>, String> {
    let ids: Vec<(String, Option<String>)> = approved.iter().map(|(i, t)| (i.clone(), Some(t.clone()))).collect();
    stop_run(cfg, &ids, false, via)
}

fn token_of(i: &Resource) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in [i.id.as_str(), &i.kind, &i.key, &i.fingerprint, i.method.as_str()].iter().flat_map(|p| p.bytes().chain(std::iter::once(0))) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn stop_run(cfg: &Config, ids: &[(String, Option<String>)], dry_run: bool, via: &str) -> Result<Vec<StopResult>, String> {
    let state = State::new(&cfg.state_dir);
    if let Some(e) = &cfg.settings_error {
        return Err(format!("Your settings can't be read, and they may keep more than the defaults do. Nothing is stopped until they read again. {e}"));
    }
    let _lock = state.try_lock()?;
    let scan = state.scan_to_act_on()?;
    if now_secs().saturating_sub(scan.scanned_at) > cfg.max_scan_age_secs {
        return Err(format!("The last scan is from {}. Run a scan again first.", scan.scanned_at_iso));
    }
    let look = Config { measure_size: false, processes: true, ..cfg.clone() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    // One look is enough to answer about many; before each stop there is a new one.
    let once = std::cell::OnceCell::new();
    let now_sessions = || -> Vec<Resource> { sessions(&look).to_vec() };
    for (id, want) in ids {
        let id = id.trim().to_string();
        let session = scan.sessions.iter().find(|s| s.id == id).cloned();
        let old = scan.processes.iter().find(|i| i.id == id).or(session.as_ref());
        let fresh = || if session.is_some() {
            if dry_run { once.get_or_init(now_sessions).clone() } else { now_sessions() }
        } else {
            discover(&look, &mut ProcScope::default())
        };
        let mut r = StopResult {
            id: id.clone(),
            name: old.map(|i| i.name.clone()).unwrap_or_default(),
            outcome: "refused".into(),
            reason: None,
            because: vec![],
            mem_bytes: old.and_then(|i| i.mem_bytes),
            swap_bytes: old.and_then(|i| i.swap_bytes),
            token: None,
        };
        let why = |i: &Resource| i.blockers.iter().map(fact_en).collect::<Vec<_>>().join("; ");
        r.reason = match old {
            _ if !seen.insert(id.clone()) => Some("listed twice".into()),
            _ if scan.shared_id(&id) => Some("more than one thing in the last scan has this id: scan again".into()),
            None => Some("not a process from the last scan".into()),
            // An agent could otherwise end another agent's session, or its own.
            Some(_) if session.is_some() && !matches!(via, "app" | "page") => {
                Some("only a person can stop a session, in the sparekit app or on its page".into())
            }
            Some(o) if !o.removable => Some(format!("the scan kept it: {}", why(o))),
            Some(o) => match fresh().into_iter().find(|i| i.same(o)) {
                None => Some("changed since the scan: it isn't running any more".into()),
                Some(n) if n.fingerprint != o.fingerprint => Some("changed since the scan".into()),
                Some(n) if !n.removable => {
                    r.because = n.blockers.clone();
                    Some(format!("not idle now: {}", why(&n)))
                }
                Some(n) if worked(o, &n, now_secs().saturating_sub(scan.scanned_at)) => Some("it has been working since the scan".into()),
                Some(n) if want.as_ref().is_some_and(|w| *w != token_of(&n)) => {
                    Some("changed since you were asked about it: look at it again".into())
                }
                Some(n) if dry_run => {
                    r.outcome = "would-stop".into();
                    r.token = Some(token_of(&n));
                    None
                }
                Some(n) => match stop_one(cfg, &n) {
                    Ok(m) => {
                        r.outcome = "stopped".into();
                        if let Some(m) = m {
                            (r.mem_bytes, r.swap_bytes) = (Some(m.ram), Some(m.swapped));
                        }
                        None
                    }
                    Err(e) => {
                        r.outcome = "failed".into();
                        Some(e)
                    }
                },
            },
        };
        if !dry_run {
            let entry = json!({
                "time": iso(now_secs()), "via": via, "id": r.id, "outcome": r.outcome, "reason": r.reason,
                "kind": old.map(|i| &i.kind), "key": old.map(|i| &i.key), "name": r.name, "mem_bytes": r.mem_bytes,
                "swap_bytes": r.swap_bytes,
            });
            if let Err(e) = state.append_log(&entry) {
                eprintln!("sparekit: {e}");
            }
        }
        out.push(r);
    }
    Ok(out)
}

/// Stop one, and say what it held in RAM right before: what stopping it gave back. None
/// when that couldn't be measured (a simulator, which `simctl` shuts down).
fn stop_one(cfg: &Config, it: &Resource) -> Result<Option<Mem>, String> {
    if it.method == "simctl-shutdown" {
        let (prog, pre) = cfg.simctl.as_ref().and_then(|c| c.split_first()).ok_or("simctl isn't available")?;
        let o = Command::new(prog).args(pre).args(["shutdown", &it.key]).output().map_err(|e| e.to_string())?;
        return if o.status.success() { Ok(None) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) };
    }
    let (pid, start) = it.fingerprint.split_once('|').ok_or("no process")?;
    terminate(pid.parse().map_err(|_| "no process")?, start, Duration::from_secs(10))
}

/// Ask a process to end, then whatever is left of the ones under it. Each is looked up by
/// pid and start time right before, so a reused pid is never signalled. Nothing is killed.
fn terminate(pid: i32, start: &str, wait: Duration) -> Result<Option<Mem>, String> {
    let procs = ps()?;
    let uid = crate::platform::uid();
    let family: Vec<(i32, String)> =
        tree(&procs, pid).iter().filter(|p| p.uid == uid).map(|p| (p.pid, p.start.clone())).collect();
    if pid <= 1 || family.first() != Some(&(pid, start.to_string())) {
        return Err("it isn't the same process any more".into());
    }
    let alive = |list: &[(i32, String)]| -> Result<Vec<(i32, String)>, String> {
        let now = ps()?;
        Ok(list.iter().filter(|(p, s)| now.iter().any(|n| n.pid == *p && n.start == *s)).cloned().collect())
    };
    let ask = crate::platform::ask_to_end;
    let settle = |list: &[(i32, String)]| -> Result<Vec<(i32, String)>, String> {
        let until = Instant::now() + wait;
        loop {
            let left = alive(list)?;
            if left.is_empty() || Instant::now() >= until {
                return Ok(left);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let held: Mem = family.iter().map(|(p, _)| memory(*p)).sum();
    ask(pid);
    if !settle(&family[..1])?.is_empty() {
        return Err("it was asked to stop and is still running; sparekit doesn't force it".into());
    }
    for (p, _) in alive(&family[1..])? {
        ask(p);
    }
    let left = settle(&family[1..])?;
    if left.is_empty() {
        Ok(Some(held))
    } else {
        Err(format!("it stopped, but {} process(es) it had started are still running", left.len()))
    }
}

/// The account `explain` and every confirmation give for a process.
pub fn describe_en(it: &Resource, full: bool) -> String {
    let mut s = format!("{}: {}", crate::items::kind_en(&it.kind), it.name);
    if let Some(m) = it.mem_bytes {
        s += &format!("\nIn RAM: {}", human_mem(m));
    }
    if let Some(m) = it.swap_bytes.filter(|m| *m > 0) {
        s += &format!("\nCompressed or in swap: {} more (ending it doesn't give this back as RAM)", human_mem(m));
    }
    if let Some(t) = it.last_used {
        s += &format!("\nRunning since: {}", iso(t));
    }
    for x in &it.facts {
        s += &format!("\n- {}", fact_en(x));
    }
    if full && !it.removable {
        s += "\nKept running, because:";
        for b in &it.blockers {
            s += &format!("\n- {}", fact_en(b));
        }
    }
    s += &format!("\nStopping it loses: {}", it.loses.iter().map(fact_en).collect::<Vec<_>>().join("; "));
    s += &format!("\nStarts again with: {}\n", fact_en(&it.comes_back));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn p(pid: i32, ppid: i32, exe: &str, args: &str) -> P {
        P {
            pid,
            ppid,
            uid: 501,
            start: format!("start {pid}"),
            elapsed: 3 * DAY,
            exe: exe.into(),
            args: args.split_whitespace().map(str::to_string).collect(),
            ..Default::default()
        }
    }
    fn snap(procs: Vec<P>) -> Snapshot {
        Snapshot { uid: 501, me: 9999, procs, tcp: Ok(vec![]), launchd: Ok(HashSet::from([2])) }
    }
    fn one(s: &Snapshot) -> Resource {
        let v = judge(s, 24);
        assert_eq!(v.len(), 1, "{v:#?}");
        v[0].clone()
    }
    fn codes(i: &Resource) -> Vec<&str> {
        i.blockers.iter().map(|b| b.code.as_str()).collect()
    }
    fn npm() -> Vec<P> {
        vec![p(10, 1, "npm run dev", "run dev"), p(11, 10, "/opt/node", "/x/node_modules/.bin/vite --key hunter2")]
    }

    #[test]
    fn an_idle_server_whose_starter_ended_can_be_stopped() {
        let i = one(&snap(npm()));
        assert_eq!((i.kind.as_str(), i.name.as_str()), ("proc-dev", "npm run dev"));
        assert!(i.removable, "{:?}", i.blockers);
        assert!(!serde_json::to_string(&i).unwrap().contains("hunter2"));
    }

    #[test]
    fn what_keeps_a_process() {
        let with = |change: &dyn Fn(&mut Snapshot)| {
            let mut s = snap(npm());
            change(&mut s);
            let i = one(&s);
            assert!(!i.removable);
            codes(&i).join(",")
        };
        assert_eq!(with(&|s| s.procs[0].elapsed = 3600), "proc_young");
        assert_eq!(with(&|s| s.procs[1].cpu = 30.0), "proc_busy");
        assert_eq!(with(&|s| s.procs[1].tty = true), "proc_tty");
        assert_eq!(with(&|s| s.tcp = Err("x".into())), "proc_net_unknown");
        assert_eq!(with(&|s| s.launchd = Err("x".into())), "proc_launchd_unknown");
        assert_eq!(with(&|s| s.me = 11), "proc_self");
        assert_eq!(with(&|s| s.procs.push(p(12, 11, "/opt/claude", ""))), "proc_agent_inside");
        assert_eq!(with(&|s| s.tcp = Ok(vec![(11, "127.0.0.1:5173->127.0.0.1:60000".into(), true)])), "proc_connected");
    }

    #[test]
    fn its_own_parts_talking_dont_keep_it() {
        let mut s = snap(npm());
        s.tcp = Ok(vec![
            (10, "127.0.0.1:1->127.0.0.1:2".into(), true),
            (11, "127.0.0.1:2->127.0.0.1:1".into(), true),
            (11, "*:5173".into(), false),
        ]);
        let i = one(&s);
        assert!(i.removable, "{:?}", i.blockers);
        assert!(i.facts.iter().any(|f| f.code == "proc_ports" && f.args["ports"] == "5173"));
    }

    #[test]
    fn never_listed() {
        let mut other = p(20, 1, "/opt/node", "/x/node_modules/.bin/vite");
        other.uid = 502;
        let s = snap(vec![
            other,
            p(2, 1, "/opt/node", "/x/node_modules/.bin/vite"),          // a launchd service
            p(21, 300, "/opt/node", "/x/node_modules/.bin/vite"),       // its starter is alive
            p(22, 1, "/Applications/A.app/Contents/MacOS/node", "x-mcp"), // an app's own
            p(23, 1, "/opt/node", "/x/bot.js"),                         // unknown: someone's program
            p(24, 1, "/opt/python3", "-c vite"),                        // code on the command line
            p(25, 1, "/opt/limactl", "hostagent"),
            p(26, 1, "/opt/java", "-jar server.jar"),
        ]);
        assert!(judge(&s, 24).is_empty(), "{:#?}", judge(&s, 24));
    }

    #[test]
    fn names() {
        let l = |exe: &str, args: &str| leftover(&p(1, 1, exe, args)).map(|(k, n)| format!("{k} {n}"));
        assert_eq!(l("/opt/node", "/x/some-mcp/dist/index.js --token abc").as_deref(), Some("proc-mcp some-mcp"));
        assert_eq!(l("/x/sparekit-mcp", "").as_deref(), Some("proc-mcp sparekit-mcp"));
        assert_eq!(l("/opt/python3.14", "-m http.server 8000").as_deref(), Some("proc-dev http.server"));
        assert_eq!(l("/opt/node", "/x/node_modules/next/dist/bin/next dev").as_deref(), Some("proc-dev next"));
        assert_eq!(l("/opt/java", "-Xmx2g org.gradle.launcher.daemon.bootstrap.GradleDaemon 9"), None, "it ends by itself");
        assert_eq!(l("/bin/zsh", "-c source /u/.claude/shell-snapshots/s.sh").as_deref(), Some("proc-shell Claude Code"));
        assert_eq!(l("/bin/zsh", "-l"), None);
        assert_eq!(l("npm run build", "run build"), None);
    }

    #[test]
    fn an_emulator_with_a_window_stays() {
        let e = "/sdk/emulator/qemu/qemu-system-aarch64-headless";
        assert!(one(&snap(vec![p(30, 1, e, "-avd Pixel -no-window")])).removable);
        assert_eq!(codes(&one(&snap(vec![p(30, 400, e, "-avd Pixel -no-window")]))), ["proc_parent"]);
        assert_eq!(codes(&one(&snap(vec![p(30, 1, e, "-avd Pixel")]))), ["proc_window"]);
        // Inside Android Studio's window, and after Studio quit.
        assert_eq!(codes(&one(&snap(vec![p(30, 400, e, "-avd Pixel -qt-hide-window")]))), ["proc_window"]);
        assert!(one(&snap(vec![p(30, 1, e, "-avd Pixel -qt-hide-window")])).removable);
    }

    #[test]
    fn an_emulator_someone_talks_to_stays_and_adb_alone_is_no_one() {
        let e = p(30, 1, "/sdk/qemu-system-aarch64-headless", "-avd Pixel -no-window");
        let mut s = snap(vec![e, p(40, 1, "/sdk/platform-tools/adb", "fork-server"), p(50, 1, "/opt/appium", "")]);
        s.tcp = Ok(vec![(30, "[::1]:5555->[::1]:600".into(), true), (40, "[::1]:600->[::1]:5555".into(), true)]);
        assert!(one(&s).removable, "{:?}", one(&s).blockers);
        s.tcp.as_mut().unwrap().extend([(30, "[::1]:8554->[::1]:700".into(), true), (50, "[::1]:700->[::1]:8554".into(), true)]);
        assert_eq!(codes(&one(&s)), ["proc_connected"]);
        s.tcp = Ok(vec![]);
        s.procs[0].cpu = 40.0;
        assert_eq!(codes(&one(&s)), ["proc_busy"]);
    }

    #[test]
    fn a_server_people_leave_on_is_theirs_to_decide() {
        for (exe, args) in [("/opt/python3", "-m http.server 80"), ("npm start", "start"), ("/opt/uvicorn", "app:app")] {
            let i = one(&snap(vec![p(10, 1, exe, args)]));
            assert_eq!(codes(&i), ["proc_server_yours"], "{exe}");
            assert_eq!(crate::outcome::of_item(&i), "review");
        }
    }

    #[test]
    fn work_between_the_scan_and_the_stop_is_seen() {
        let at = |secs| Resource { kind: "proc-dev".into(), cpu_secs: Some(secs), ..Default::default() };
        assert!(!worked(&at(100.0), &at(101.5), 600));
        assert!(worked(&at(100.0), &at(130.0), 600));
        assert!(worked(&Resource::default(), &at(1.0), 600), "an old scan didn't measure it");
        assert_eq!(cpu_time("3:06.98"), Some(186.98));
        assert_eq!(cpu_time("1234:00.50"), Some(74040.5));
    }

    #[test]
    fn simulators_by_boot_time() {
        let v = json!({"devices": {"rt": [
            {"udid": "A", "name": "Old", "state": "Booted", "lastBootedAt": "2026-01-01T00:00:00Z"},
            {"udid": "B", "name": "Off", "state": "Shutdown"},
            {"udid": "C", "name": "No date", "state": "Booted"}]}});
        let now = parse_iso("2026-01-03T00:00:00Z").unwrap();
        let r = simulators(&v, &[], now, 24);
        assert_eq!(r.len(), 2);
        assert!(r[0].0.removable);
        assert_eq!(codes(&r[1].0), ["proc_age_unknown"]);
        // The process tells the time when simctl doesn't.
        let root = p(4, 1, "launchd_sim", "/x/Devices/C/data/launchd_bootstrap.plist");
        assert!(simulators(&v, &[root], now, 24)[1].0.removable);
        let app = p(5, 1, "/X/Simulator.app/Contents/MacOS/Simulator", "");
        assert_eq!(codes(&simulators(&v, &[app], now, 24)[0].0), ["proc_window"]);
    }

    #[test]
    fn reading_the_tools_output() {
        assert_eq!(etime("26-01:02:03"), Some(26 * DAY + 3723));
        assert_eq!(etime("05:07"), Some(307));
        let names = HashMap::from([(7, "/a b/node")]);
        let l = "  7     1   501 Ss     0.4   0:01.50 ??       02-03:04:05 Sun Dec 13 10:00:00 2026     /a b/node x.js --y";
        let x = parse_ps(l, &names).unwrap();
        assert_eq!((x.ppid, x.tty, x.start.as_str()), (1, false, "Sun Dec 13 10:00:00 2026"));
        assert_eq!(x.args, ["x.js", "--y"]);
        assert!(parse_ps(&l.replace("Ss", "Z "), &names).is_none());
        assert_eq!(parse_tcp("p7\nf3\nn*:80\nTST=LISTEN\nTQR=0\nf4\nna->b\nTST=ESTABLISHED\n").len(), 2);
    }

    /// A process may put its command line in its name (safety rule 9): none of it is shown.
    #[test]
    fn a_name_that_holds_arguments_shows_only_the_program() {
        let named = "mcp --header Authorization: Bearer s3cret/abcdef";
        let names = HashMap::from([(7, crate::util::program_path(named))]);
        let l = format!("7 1 501 S 0.4 0:01.50 ?? 02-03:04:05 Sun Dec 13 10:00:00 2026 {named}");
        let x = parse_ps(&l, &names).unwrap();
        assert_eq!(x.exe, "mcp");
        // However the name got in, only the program comes out.
        let raw = p(8, 1, "tool --token=s3cret", "");
        let odd = p(9, 1, "k:s3cret", "");
        assert_eq!(shown_names([&x, &raw, &odd, &p(10, 1, "/bin/zsh", "")].into_iter()), ["mcp", "tool"]);
        let mut s = snap(vec![x, raw]);
        s.procs.push(p(11, 7, "/usr/bin/x-mcp", "--key s3cret"));
        assert!(!format!("{:?}", judge(&s, 0)).contains("s3cret"));
        // A path that isn't a file is not taken whole; one with spaces that is, is.
        assert_eq!(crate::util::program_path("/opt/none/tool s3cret"), "/opt/none/tool");
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a b");
        std::fs::write(&f, "").unwrap();
        assert_eq!(crate::util::program_path(f.to_str().unwrap()), f.to_str().unwrap());
    }

    /// What a session started for itself doesn't keep it; what it was asked to run does.
    #[test]
    fn a_quiet_session_is_told_from_one_with_work_in_it() {
        let now = 100 * DAY;
        let rec = crate::hosts::ClaudeProc {
            pid: 10,
            cwd: "/w".into(),
            name: None,
            session_id: Some("s".into()),
            status: Some("idle".into()),
            status_since: Some(now - 2 * DAY),
            started: Some(now - 3 * DAY),
            entrypoint: Some("claude-desktop".into()),
        };
        let look = |rec: &crate::hosts::ClaudeProc, root: P, kids: Vec<P>| -> Vec<String> {
            let all: Vec<&P> = std::iter::once(&root).chain(&kids).collect();
            let back = Back { saved: true, in_app: true };
            keeps("Claude Code", Some(rec), &root, &all, back, now, 24, 1).0.into_iter().map(|b| b.code).collect()
        };
        let root = || p(10, 1, "/x/claude", "");
        let later = |exe: &str, args: &str| P { elapsed: DAY, ..p(11, 10, exe, args) };
        let none: [&str; 0] = [];
        assert_eq!(look(&rec, root(), vec![p(11, 10, "node", "/s/server.js")]), none);
        assert_eq!(look(&rec, root(), vec![later("/b/some-mcp", ""), later("node", "/s/x-mcp/index.js")]), none);
        assert_eq!(look(&rec, root(), vec![later("git", "-c protocol.ext.allow=never log")]), none);
        let run = ["session_running"];
        assert_eq!(look(&rec, root(), vec![later("node", "server.js")]), run);
        assert_eq!(look(&rec, root(), vec![later("/x/claude", "-p go")]), run);
        assert_eq!(look(&rec, root(), vec![p(11, 10, "/bin/zsh", "-c source /h/.claude/shell-snapshots/s.sh")]), run);
        assert_eq!(look(&rec, root(), vec![p(11, 10, "/n/vite", "")]), run);
        assert_eq!(look(&rec, P { cpu: 9.0, ..root() }, vec![]), ["proc_busy"]);
        // sparekit runs under it.
        assert_eq!(look(&rec, root(), vec![p(1, 10, "/b/some-mcp", "")]), ["proc_self"]);
        // The record is of a program that had this pid before.
        assert_eq!(look(&rec, P { elapsed: DAY, ..root() }, vec![]), ["session_no_record"]);
        assert_eq!(look(&rec, p(10, 1, "/x/other", ""), vec![]), ["session_no_record"]);
        let old = crate::hosts::ClaudeProc { status: None, ..rec.clone() };
        assert_eq!(look(&old, root(), vec![]), ["session_no_record"]);
    }

    /// The only process ever signalled here is one this test started.
    #[test]
    fn asks_its_own_child_to_end() {
        let mut c = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = c.id() as i32;
        let start = ps().unwrap().into_iter().find(|p| p.pid == pid).unwrap().start;
        assert!(terminate(pid, "another start", Duration::from_secs(1)).is_err());
        assert!(c.try_wait().unwrap().is_none());
        // What it held right before is what stopping it gave back.
        let held = terminate(pid, &start, Duration::from_secs(5)).unwrap().unwrap();
        assert!(held.ram > 0);
        c.wait().unwrap();
    }
}
