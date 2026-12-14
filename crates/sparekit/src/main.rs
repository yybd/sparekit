use clap::{Parser, Subcommand};
use sparekit_core::util::{human, tilde};
use sparekit_core::{explain, remove, scan, Config, State, Worktree};
use std::path::PathBuf;
use std::process::ExitCode;

/// Free disk space on a developer machine without losing work.
#[derive(Parser)]
#[command(name = "sparekit", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Find agent worktrees and say which ones are safe to remove. Removes nothing.
    Scan {
        /// Folders to look in. Default: ~/Developer, ~/Projects, ~/code, ~/src (those that exist).
        roots: Vec<PathBuf>,
        /// Print the full result as JSON.
        #[arg(long)]
        json: bool,
        /// A worktree no host record covers counts as held if touched within this many days.
        #[arg(long, default_value_t = 7)]
        recent_days: u32,
        /// Skip measuring sizes (faster).
        #[arg(long)]
        no_size: bool,
    },
    /// Explain one worktree from the last scan.
    Explain { id: String },
    /// Remove worktrees by id from the last scan, with `git worktree remove` (never --force).
    Remove {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Recheck and say what would be removed, without removing.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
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
        } => {
            cfg.recent_days = recent_days;
            cfg.measure_size = !no_size;
            let roots = if roots.is_empty() {
                Config::default_roots()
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
            match r.worktrees.iter().find(|w| w.id == id) {
                Some(w) => print!("{}", explain(w)),
                None => return fail(&format!("{id} isn't an id from the last scan")),
            }
        }
        Cmd::Remove { ids, dry_run, json } => {
            let rep = match remove(&cfg, &ids, dry_run, "cli") {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap());
            } else {
                for r in &rep.results {
                    let path = r.path.as_deref().map(tilde).unwrap_or_default();
                    match r.outcome.as_str() {
                        "removed" => println!(
                            "removed  {}  {path}  (free space +{})",
                            r.id,
                            r.freed_bytes.map(|b| human(b.max(0) as u64)).unwrap_or("?".into())
                        ),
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

fn fail(e: &str) -> ExitCode {
    eprintln!("sparekit: {e}");
    ExitCode::from(1)
}

fn status(w: &Worktree) -> &'static str {
    if w.removable {
        "removable"
    } else if w.dirty.unwrap_or(1) > 0 {
        "uncommitted"
    } else if !w.in_use.is_empty() || w.in_use_unknown {
        "in use"
    } else if let Some(h) = &w.held {
        if h.by == "recent" {
            "recent"
        } else {
            "session"
        }
    } else if w.locked.is_some() {
        "locked"
    } else {
        "kept"
    }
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
            let merged = match w.merged {
                Some(true) => "yes".to_string(),
                Some(false) => format!("+{}", w.ahead.unwrap_or(0)),
                None => "?".into(),
            };
            let branch = w.branch.clone().unwrap_or_else(|| "(detached)".into());
            println!(
                "{:<8} {:>9}  {:<11}  {:<8}  {}  [{}]",
                w.id,
                w.size_bytes.map(human).unwrap_or_else(|| "-".into()),
                status(w),
                merged,
                tilde(&w.path),
                branch
            );
            if !w.removable {
                if let Some(b) = w.blockers.first() {
                    println!("{:<8} {:>9}  └ {b}", "", "");
                }
            }
        }
    }
    let t = &r.totals;
    println!();
    println!(
        "{} worktree(s). Removable: {} ({}). Kept: {} ({}).",
        t.count,
        t.removable_count,
        human(t.removable_bytes),
        t.blocked_count,
        human(t.blocked_bytes)
    );
    for n in &r.notes {
        println!("note: {n}");
    }
    if t.removable_count > 0 {
        println!("Details: sparekit explain <id>. Remove: sparekit remove <id>… (try --dry-run first).");
    }
}

fn join_roots(r: &sparekit_core::ScanReport) -> String {
    r.roots.iter().map(|p| tilde(p)).collect::<Vec<_>>().join(", ")
}
