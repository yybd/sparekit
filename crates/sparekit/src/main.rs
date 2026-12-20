use clap::{Parser, Subcommand};
use sparekit_core::util::{human, human_mem, tilde};
use sparekit_core::{fact_en, kind_en, remove, remove_approved, removed, restore, scan, stop, stop_approved, Config, Resource, State, Worktree};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// Free disk space on a developer machine without losing work.
#[derive(Parser)]
#[command(name = "sparekit", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Find agent worktrees, simulators, emulators, VMs, build output and caches, and say
    /// which ones are safe to remove. Removes nothing.
    Scan {
        /// Folders to look in. Default: ~/Developer, ~/Projects, ~/code, ~/src (those that exist).
        roots: Vec<PathBuf>,
        /// Print the full result as JSON.
        #[arg(long)]
        json: bool,
        /// Kept if used within this many days: a worktree no host record covers, a simulator,
        /// an emulator or a runtime.
        /// It can raise what your settings say, not lower it.
        #[arg(long)]
        recent_days: Option<u32>,
        /// Skip measuring sizes (faster).
        #[arg(long)]
        no_size: bool,
        /// Skip simulators, emulators and VMs.
        #[arg(long)]
        no_devices: bool,
        /// Skip build output and caches (DerivedData, stale build folders, package caches).
        #[arg(long)]
        no_caches: bool,
        /// Skip local AI models and agents' data.
        #[arg(long)]
        no_ai: bool,
        /// Skip forgotten processes.
        #[arg(long)]
        no_processes: bool,
    },
    /// Explain one id from the last scan.
    Explain { id: String },
    /// Remove by id from the last scan: worktrees with `git worktree remove` (never --force),
    /// simulators and runtimes with simctl, Android emulators and images to the Trash.
    Remove {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Recheck and say what would be removed, without removing.
        #[arg(long)]
        dry_run: bool,
        /// Taken away: a person answers each removal.
        #[arg(long, hide = true)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Stop forgotten processes by id from the last scan: emulators, simulators, and dev or
    /// MCP servers whose starter has ended. Each is asked to end, never killed.
    Stop {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Recheck and say what would be stopped, without stopping.
        #[arg(long)]
        dry_run: bool,
        /// Taken away: a person answers each stop.
        #[arg(long, hide = true)]
        yes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Put back what sparekit removed. With no id, list what can come back.
    /// A worktree comes back from its branch with the git-ignored files sparekit copied out;
    /// Android emulators and images come back from the Trash.
    Restore {
        ids: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// On a machine no one sits at: remove, without asking, what the policy approved
    /// beforehand allows. Only what a scan would offer a person, only kinds that come back
    /// by themselves, and only with a policy file root owns (docs/policy.md).
    RunPolicy {
        /// Say what would go, and remove nothing.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// On a machine with no trash: what sparekit holds of what it removed, and when each
    /// is deleted. `--empty` deletes it all now, after asking: it can't be restored then.
    Held {
        #[arg(long)]
        empty: bool,
        #[arg(long)]
        json: bool,
    },
    /// What sparekit removed, what it checked then, and what came back.
    Receipt {
        #[arg(long)]
        json: bool,
    },
    /// The rules sparekit decides by: each value, its default, and what you changed.
    Rules,
    /// Open a live page with the latest scan, rescanned every few minutes. It asks before it removes.
    Serve {
        /// Port on 127.0.0.1. Taken: any free port.
        #[arg(long, default_value_t = sparekit_core::web::DEFAULT_PORT)]
        port: u16,
        /// Minutes between scans.
        #[arg(long, default_value_t = 5)]
        every: u64,
        /// Don't open the browser.
        #[arg(long)]
        no_open: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut cfg = Config::from_env();
    match cli.cmd {
        Cmd::Scan {
            roots,
            json,
            recent_days,
            no_size,
            no_devices,
            no_caches,
            no_ai,
            no_processes,
        } => {
            cfg.ai &= !no_ai;
            cfg.processes &= !no_processes;
            cfg.caches &= !no_caches;
            if let Some(d) = recent_days {
                if d < cfg.recent_days {
                    eprintln!("sparekit: --recent-days {d} is below your settings ({}); the settings stand. Change them in {}", cfg.recent_days, tilde(&sparekit_core::settings::path(&cfg.state_dir)));
                }
                cfg.at_least_days(d);
            }
            cfg.measure_size = !no_size;
            cfg.devices &= !no_devices;
            let roots = if roots.is_empty() {
                cfg.scan_roots()
            } else {
                roots
            };
            if roots.is_empty() {
                eprintln!("sparekit: no folder to scan. Name one: sparekit scan ~/code");
                return ExitCode::from(2);
            }
            match scan(&cfg, &roots) {
                Ok(r) if json => println!("{}", serde_json::to_string_pretty(&r).unwrap()),
                Ok(r) => print_scan(&r),
                Err(e) => return fail(&e),
            }
        }
        Cmd::Explain { id } => {
            let r = match State::new(&cfg.state_dir).load_scan() {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            match r.explain_id(&id) {
                Some(text) => print!("{text}"),
                None => return fail(&format!("{id} isn't an id from the last scan")),
            }
        }
        Cmd::Rules => print_rules(&cfg),
        Cmd::RunPolicy { dry_run, json } => {
            let path = sparekit_core::policy::path(&cfg);
            let run = match sparekit_core::policy::run(&cfg, &path, sparekit_core::policy::ADMIN, dry_run) {
                Ok(r) => r,
                Err(e) => return fail(&format!("nothing removed by policy: {e}")),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&run).unwrap());
            } else {
                let verb = if dry_run { "would remove" } else { "removed" };
                println!("Policy {} (until {}):", run.policy.hash, sparekit_core::util::iso(run.policy.until).get(..10).unwrap_or(""));
                for r in &run.removed {
                    let size = r.frees_bytes.or(r.size_bytes).map(human).unwrap_or_else(|| "-".into());
                    println!("  {verb}  {}  {size}", r.path.as_deref().map(tilde).unwrap_or_else(|| r.id.clone()));
                }
                for r in &run.refused {
                    println!("  kept  {}: {}", r.path.as_deref().map(tilde).unwrap_or_else(|| r.id.clone()), r.reason.as_deref().unwrap_or(""));
                }
                if !run.over_cap.is_empty() {
                    println!("  {} more left: the run's cap was reached", run.over_cap.len());
                }
                if !run.unmeasured.is_empty() {
                    println!("  {} more left: what they free couldn't be measured, so the cap can't be kept", run.unmeasured.len());
                }
                if run.removed.is_empty() {
                    println!("  nothing to remove");
                } else if !dry_run {
                    println!("Free space gained, measured: {}", human(run.freed_bytes.max(0) as u64));
                }
            }
        }
        Cmd::Receipt { json } => {
            let list = match sparekit_core::proof::history(&cfg) {
                Ok(l) => l,
                Err(e) => return fail(&e),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&list).unwrap());
            } else if list.is_empty() {
                println!("sparekit hasn't removed anything.");
            }
            for r in list.iter().filter(|_| !json) {
                println!("{}  removed {}  {}  {}", r.id, r.time, kind_en(&r.kind), r.path.as_deref().map(tilde).unwrap_or(r.name.clone()));
                match r.freed_bytes {
                    // Where it went is where this machine puts what it removes.
                    _ if r.trashed => match sparekit_core::own_trash::went(&cfg) {
                        (held @ "held by sparekit", then) => println!("  {held}: {then}"),
                        _ => println!("  in the Trash: its space comes back when you empty it"),
                    },
                    Some(b) => println!("  free space gained, measured: {}", human(b.max(0) as u64)),
                    None => println!("  free space gained: not measured"),
                }
                for c in &r.checks {
                    println!("  {}", sparekit_core::proof::en(c));
                }
                match (&r.restored_at, r.restorable) {
                    (Some(t), _) => {
                        println!("  restored {t}");
                        for c in &r.restored_checks {
                            println!("    {}", sparekit_core::proof::en(c));
                        }
                    }
                    (None, true) => println!("  can come back{}: sparekit restore {}", r.partly.as_ref().map(|p| format!(" in part ({p})")).unwrap_or_default(), r.removal),
                    (None, false) => println!("  can't come back: {}", r.why_not.as_deref().unwrap_or("")),
                }
            }
        }
        Cmd::Serve { port, every, no_open } => {
            let page = match sparekit_core::web::start(&cfg, port, Duration::from_secs(every.max(1) * 60), sparekit_core::web::system_asker(), "page") {
                Ok(p) => p,
                Err(e) => return fail(&e),
            };
            let url = page.url();
            println!("sparekit page: {url}  (Ctrl-C to stop)");
            if !no_open {
                let _ = std::process::Command::new("open").arg(url).status();
            }
            loop {
                std::thread::park();
            }
        }
        Cmd::Held { empty, json } => {
            use sparekit_core::own_trash;
            let Some((dir, true)) = own_trash::bin(&cfg) else {
                println!("This machine has a trash: what sparekit removes goes there, and emptying it is yours to do.");
                return ExitCode::SUCCESS;
            };
            let list = own_trash::waiting(&cfg);
            if json && !empty {
                println!("{}", serde_json::to_string_pretty(&list).unwrap());
                return ExitCode::SUCCESS;
            }
            if list.is_empty() {
                println!("Nothing is held in {}.", tilde(dir));
                return ExitCode::SUCCESS;
            }
            let now = sparekit_core::util::now_secs();
            for w in &list {
                let left = w.goes_at.saturating_sub(now) / 86_400;
                println!("{}  removed {}  deleted in {left} day(s)", human(w.bytes), &sparekit_core::util::iso(w.since)[..10]);
                println!("  {}", w.holds.join(", "));
            }
            let total = human(list.iter().map(|w| w.bytes).sum());
            println!("{total} held in {}. Bring one back: sparekit restore", tilde(dir));
            if !empty {
                return ExitCode::SUCCESS;
            }
            if !std::io::stdin().is_terminal() {
                return fail("not run from a terminal, so there's no one to ask, and nothing is deleted without an answer.");
            }
            print!("\nDelete all {} of it now? It can't be restored after that. [y/N] ", list.len());
            std::io::stdout().flush().ok();
            let mut answer = String::new();
            if std::io::stdin().read_line(&mut answer).is_err() || !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
                println!("Nothing deleted.");
                return ExitCode::SUCCESS;
            }
            match own_trash::empty(&cfg) {
                Ok(gone) => println!("Deleted {} folder(s): {total} is free.", gone.len()),
                Err(e) => return fail(&e),
            }
        }
        Cmd::Restore { ids, json } => {
            if ids.is_empty() {
                let list = match removed(&cfg) {
                    Ok(l) => l,
                    Err(e) => return fail(&e),
                };
                if json {
                    println!("{}", serde_json::to_string_pretty(&list).unwrap());
                } else if list.is_empty() {
                    println!("Nothing removed by sparekit is waiting to be restored.");
                } else {
                    for r in &list {
                        let path = r.path.as_deref().map(tilde).unwrap_or_default();
                        println!("{}  {}  {}  {path}", r.id, &r.time[..r.time.len().min(16)], kind_en(&r.kind));
                        match &r.why_not {
                            None => match &r.partly {
                                None => println!("  can come back: sparekit restore {}", r.removal),
                                Some(p) => println!("  can come back in part: sparekit restore {}\n  {p}", r.removal),
                            },
                            Some(w) => println!("  can't come back: {w}"),
                        }
                    }
                }
                return ExitCode::SUCCESS;
            }
            let res = match restore(&cfg, &ids, "cli") {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                for r in &res {
                    let path = r.path.as_deref().map(tilde).unwrap_or_default();
                    match &r.reason {
                        None => println!("{}  {}  {path}", r.outcome, r.id),
                        Some(why) => println!("{}  {}  {path}: {why}", r.outcome, r.id),
                    }
                    for n in &r.notes {
                        println!("  {n}");
                    }
                    for c in &r.checks {
                        println!("  {}", sparekit_core::proof::en(c));
                    }
                }
            }
            if res.iter().any(|r| r.outcome != "restored") {
                return ExitCode::from(1);
            }
        }
        Cmd::Stop { ids, dry_run, yes, json } => {
            if yes {
                return fail(NO_YES);
            }
            let asked = if !dry_run {
                match ask_stop(&cfg, &ids) {
                    Ok(Some(chosen)) => Some(chosen),
                    Ok(None) => return ExitCode::from(1),
                    Err(e) => return fail(&e),
                }
            } else {
                None
            };
            let res = match asked {
                Some(chosen) => stop_approved(&cfg, &chosen, "cli"),
                None => stop(&cfg, &ids, dry_run, "cli"),
            };
            let res = match res {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap());
            } else {
                for r in &res {
                    let why = r.reason.as_ref().map(|w| format!(": {w}")).unwrap_or_default();
                    println!("{}  {}  {}{why}", r.outcome.replace('-', " "), r.id, r.name);
                }
                let gave: u64 = res.iter().filter(|r| r.outcome == "stopped").filter_map(|r| r.mem_bytes).sum();
                if gave > 0 {
                    println!("They held {} of RAM right before; that much came back, at most.", human_mem(gave));
                }
            }
            if res.iter().any(|r| r.outcome == "refused" || r.outcome == "failed") {
                return ExitCode::from(1);
            }
        }
        Cmd::Remove { ids, dry_run, yes, json } => {
            if yes {
                return fail(NO_YES);
            }
            // Only what was shown and answered yes to is removed.
            let done = if !dry_run {
                match ask(&cfg, &ids) {
                    Ok(Some(chosen)) => remove_approved(&cfg, &chosen, "cli"),
                    Ok(None) => return ExitCode::from(1),
                    Err(e) => return fail(&e),
                }
            } else {
                remove(&cfg, &ids, dry_run, "cli")
            };
            let rep = match done {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                for r in &rep.results {
                    let path = r.path.as_deref().map(tilde).unwrap_or_default();
                    match r.outcome.as_str() {
                        "removed" if !r.trashed.is_empty() => {
                            let (went, frees) = sparekit_core::own_trash::went(&cfg);
                            println!("{went}  {}  {path}  ({}: {frees})", r.id, r.size_bytes.map(human).unwrap_or("its space".into()))
                        }
                        "removed" => {
                            println!(
                                "removed  {}  {path}  (free space +{})",
                                r.id,
                                r.freed_bytes.map(|b| human(b.max(0) as u64)).unwrap_or("?".into())
                            );
                            if let Some(d) = &r.saved {
                                println!("  its git-ignored files were copied to {} first: sparekit restore {} puts it back", tilde(d), r.id);
                            }
                        }
                        _ => {}
                    }
                    for c in &r.checks {
                        println!("  {}", sparekit_core::proof::en(c));
                    }
                    match r.outcome.as_str() {
                        "removed" => {}
                        "would-remove" => println!("would remove  {}  {path}", r.id),
                        other => println!(
                            "{other}  {}  {path}: {}",
                            r.id,
                            r.reason.as_deref().unwrap_or("")
                        ),
                    }
                }
                if !dry_run {
                    println!(
                        "Free space gained, measured: {}",
                        human(rep.freed_bytes.max(0) as u64)
                    );
                }
            }
            if rep
                .results
                .iter()
                .any(|r| r.outcome == "refused" || r.outcome == "failed")
            {
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}

/// A script could pass `--yes` as easily as a person, and so could an agent with a shell.
const NO_YES: &str = "--yes was taken away: a person answers before anything is removed or stopped. \
                      Run it from a terminal and answer, or use the sparekit app or its page. --dry-run shows what would go.";
const NO_ONE: &str = "not run from a terminal, so there's no one to ask, and nothing is removed or stopped without an answer. \
                      Use the sparekit app or its page, or --dry-run to look first.";

/// Recheck the ids (dry run), show what would go, and ask. Some(ids that pass) on yes.
fn ask(cfg: &Config, ids: &[String]) -> Result<Option<Vec<(String, String)>>, String> {
    if !std::io::stdin().is_terminal() {
        return Err(NO_ONE.into());
    }
    let preview = remove(cfg, ids, true, "cli")?;
    let last = State::new(&cfg.state_dir).load_scan()?;
    let mut ok = Vec::new();
    for r in &preview.results {
        let path = r.path.as_deref().map(tilde).unwrap_or_default();
        if r.outcome == "would-remove" {
            println!("\n{}  {path}", r.id);
            if let Some(text) = last.summary_id(&r.id) {
                for l in text.lines() {
                    println!("  {l}");
                }
            }
            ok.push((r.id.clone(), r.token.clone().unwrap_or_default()));
        } else {
            println!("  kept {}  {path}: {}", r.id, r.reason.as_deref().unwrap_or(""));
        }
    }
    if ok.is_empty() {
        println!("Nothing to remove.");
        return Ok(None);
    }
    print!("\nRemove {} item(s)? [y/N] ", ok.len());
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(Some(ok))
    } else {
        println!("Nothing removed.");
        Ok(None)
    }
}

/// The same for processes.
fn ask_stop(cfg: &Config, ids: &[String]) -> Result<Option<Vec<(String, String)>>, String> {
    if !std::io::stdin().is_terminal() {
        return Err(NO_ONE.into());
    }
    let preview = stop(cfg, ids, true, "cli")?;
    let last = State::new(&cfg.state_dir).load_scan()?;
    let mut ok = Vec::new();
    for r in preview {
        if r.outcome == "would-stop" {
            println!("\n{}  {}", r.id, last.summary_id(&r.id).unwrap_or_default().replace('\n', "\n  "));
            if let Some(t) = r.token {
                ok.push((r.id, t));
            }
        } else {
            println!("  left running {}  {}: {}", r.id, r.name, r.reason.as_deref().unwrap_or(""));
        }
    }
    if ok.is_empty() {
        println!("Nothing to stop.");
        return Ok(None);
    }
    print!("\nStop {} process(es)? [y/N] ", ok.len());
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(Some(ok))
    } else {
        println!("Nothing stopped.");
        Ok(None)
    }
}

fn fail(e: &str) -> ExitCode {
    eprintln!("sparekit: {e}");
    ExitCode::from(1)
}

fn status(w: &Worktree) -> &'static str {
    if w.removable {
        "removable"
    } else if w.wt().dirty.unwrap_or(1) > 0 {
        "uncommitted"
    } else if !w.wt().in_use.is_empty() || w.wt().in_use_unknown {
        "in use"
    } else if let Some(h) = &w.wt().held {
        if h.by == "recent" {
            "recent"
        } else {
            "session"
        }
    } else if w.wt().locked.is_some() {
        "locked"
    } else {
        "kept"
    }
}

fn rule_en(r: &sparekit_core::settings::Rule) -> String {
    let what = match r.key.as_str() {
        "recent_days" => "a worktree no session record covers, or a scratch folder, is kept after its last change for",
        "device_days" => "a simulator, its runtime or an emulator is kept after its last use for",
        "tool_days" => "DerivedData, device support and tool versions are kept after their last use for",
        "model_idle_days" => "a downloaded model is kept after it was downloaded or last read for",
        "hold_days" => "what was removed is held, and can be restored, before it is deleted for",
        "worktree_build_days" => "build folders in a worktree that stays are kept until it has been quiet for",
        "build_stale_days" => "a repo's build folders are kept until nobody has worked in it for",
        "min_process_hours" => "a forgotten process is kept until it has run for",
        "session_quiet_hours" => "an agent session can't be stopped on the page until it has been quiet for",
        "save_limit_mb" => "a worktree's local files are copied out before it goes, up to",
        _ => "build folders, models and scratch folders aren't listed under",
    };
    let mark = match (r.changed, r.looser) {
        (false, _) => "default".to_string(),
        (true, true) => format!("YOU CHANGED IT: the default is {} {}, so more is offered", r.default, r.unit),
        (true, false) => format!("you changed it: the default is {} {}", r.default, r.unit),
    };
    format!("{:<20} {:>5} {:<5}  {what}  ({mark})", r.key, r.value, r.unit)
}

fn print_rules(cfg: &Config) {
    let file = sparekit_core::settings::path(&cfg.state_dir);
    if let Some(e) = &cfg.settings_error {
        println!("Your settings can't be read, so nothing is removed until they are fixed:\n  {e}\n");
    }
    for r in &cfg.rules {
        println!("{}", rule_en(r));
    }
    let list = |name: &str, v: Vec<String>| println!("{:<20} {}", name, if v.is_empty() { "-".into() } else { v.join(", ") });
    list("keep", cfg.keep.iter().map(|p| tilde(p)).collect());
    list("local_files", cfg.local_files.clone());
    list("roots", cfg.roots.iter().map(|p| tilde(p)).collect());
    list("skip", cfg.skipped.clone());
    list("skip_kinds", cfg.skip_kinds.clone());
    println!("\nChange them in {} (JSON, the names on the left). Only you can: no flag and no agent tool lowers a rule.", tilde(&file));
    println!("Example: {{\"build_stale_days\": 60, \"keep\": [\"~/code/atlas\"], \"local_files\": [\"*.sqlite\"]}}");
}

fn print_scan(r: &sparekit_core::ScanReport) {
    if r.worktrees.is_empty() {
        println!("No agent worktrees found under {}.", join_roots(r));
    } else {
        println!(
            "{:<8} {:>9}  {:<11}  {:<8}  PATH / BRANCH",
            "ID", "SIZE", "STATUS", "MERGED"
        );
        for w in &r.worktrees {
            let merged = match w.wt().merged {
                Some(true) => "yes".to_string(),
                Some(false) => format!("+{}", w.wt().ahead.unwrap_or(0)),
                None => "?".into(),
            };
            let branch = w.wt().branch.clone().unwrap_or_else(|| "(detached)".into());
            println!(
                "{:<8} {:>9}  {:<11}  {:<8}  {}  [{}]",
                w.id,
                w.size_bytes.map(human).unwrap_or_else(|| "-".into()),
                status(w),
                merged,
                tilde(w.dir()),
                branch
            );
            if !w.removable {
                if let Some(b) = w.why().first() {
                    println!("{:<8} {:>9}  └ {b}", "", "");
                }
            }
        }
    }
    if !r.items.is_empty() {
        println!();
        println!("{:<8} {:>9}  {:<10}  {:<22}  NAME", "ID", "SIZE", "STATUS", "KIND");
        for i in &r.items {
            println!(
                "{:<8} {:>9}  {:<10}  {:<22}  {}",
                i.id,
                i.size_bytes.map(human).unwrap_or_else(|| "-".into()),
                item_status(i),
                kind_en(&i.kind),
                i.name
            );
            match i.holdings.first() {
                Some(b) if !i.removable => println!("{:<8} {:>9}  └ {}", "", "", fact_en(b)),
                _ => {
                    if let Some(l) = i.loses.first() {
                        println!("{:<8} {:>9}  └ loses {}", "", "", fact_en(l));
                    }
                }
            }
        }
    }
    if !r.processes.is_empty() {
        println!();
        println!("{:<8} {:>9}  {:<10}  {:<22}  FORGOTTEN PROCESS", "ID", "MEMORY", "STATUS", "KIND");
        for i in &r.processes {
            println!(
                "{:<8} {:>9}  {:<10}  {:<22}  {}",
                i.id,
                i.mem_bytes.map(human_mem).unwrap_or_else(|| "-".into()),
                if i.removable { "can stop" } else { "kept" },
                kind_en(&i.kind),
                i.name
            );
            if let Some(b) = i.holdings.first() {
                println!("{:<8} {:>9}  └ {}", "", "", fact_en(b));
            }
        }
    }
    let t = &r.totals;
    println!();
    println!("Looked at:");
    for src in &r.sources {
        println!("  - {src}");
    }
    println!();
    println!(
        "{} worktree(s), {} other item(s). Removable: {} ({}{}). Kept: {} ({}).",
        r.worktrees.len(),
        r.items.len(),
        t.removable_count,
        human(t.removable_bytes),
        sparekit_core::frees_en(Some(t.removable_bytes), t.removable_frees_bytes),
        t.blocked_count,
        human(t.blocked_bytes)
    );
    for n in &r.notes {
        println!("note: {n}");
    }
    if let Some(e) = &r.settings_error {
        println!("Your settings can't be read, so nothing is removed until they are fixed: {e}");
    }
    for x in r.rules.iter().filter(|x| x.changed) {
        println!("rule: {}", rule_en(x));
    }
    if !r.keep.is_empty() {
        println!("rule: you always keep {}", r.keep.iter().map(|p| tilde(p)).collect::<Vec<_>>().join(", "));
    }
    if !r.kinds_off.is_empty() {
        println!("rule: you turned off {} (still checked, so they keep what holds them; not listed)", r.kinds_off.join(", "));
    }
    if t.removable_count > 0 {
        println!("Details: sparekit explain <id>. Remove: sparekit remove <id>… (asks first).");
    }
    if r.processes.iter().any(|p| p.removable) {
        println!("Stop a process: sparekit stop <id>… (asks first).");
    }
    if t.count > 0 {
        println!("Live page: sparekit serve");
    }
}

fn item_status(i: &Resource) -> &'static str {
    if i.removable {
        return "removable";
    }
    match i.holdings.first().map(|b| b.code.as_str()) {
        Some("booted" | "emulator_running" | "devices_booted" | "procs_unknown" | "procs_in_repo" | "procs_unknown_repo" | "model_open" | "open_unknown"
            | "wt_in_use" | "wt_in_use_unknown") => "in use",
        Some("recent" | "repo_recent" | "installed_recent" | "wt_recent" | "wt_session_recent") => "recent",
        Some("used_by_avds" | "devices_with_apps" | "newest_support" | "not_ignored" | "tracked_files" | "release_files" | "version_used"
            | "version_newest" | "ndk_unclear" | "playwright_used" | "playwright_unclear" | "rust_default" | "rust_no_default") => "needed",
        Some("vm_report_only" | "vm_computer_report_only" | "cache_report_only" | "ai_report_only" | "archive_report_only") => "shown only",
        _ => "kept",
    }
}

fn join_roots(r: &sparekit_core::ScanReport) -> String {
    r.roots.iter().map(|p| tilde(p)).collect::<Vec<_>>().join(", ")
}
