use crate::classify::{classify, Ctx};
use crate::config::Config;
use crate::discover::discover;
use crate::model::{ScanReport, Totals, Worktree};
use crate::size::allocated_all;
use crate::state::State;
use crate::util::{canon, human, iso, now_secs, tilde};
use std::path::PathBuf;

pub const SIZE_NOTE: &str = "Sizes are allocated blocks. Blocks shared between worktrees \
(pnpm hard links, APFS clones) count again in each, so removing them can free less than \
the sizes add up to. A removal reports the free space it actually measured.";

/// Find and classify every worktree under `roots`, and save the result as the last scan.
/// Only ids from this saved scan can be removed.
pub fn scan(cfg: &Config, roots: &[PathBuf]) -> Result<ScanReport, String> {
    let mut notes = Vec::new();
    let mut good_roots = Vec::new();
    for r in roots {
        if r.is_dir() {
            good_roots.push(canon(r));
        } else {
            notes.push(format!("{} isn't a folder; skipped.", r.display()));
        }
    }
    let (found, discover_notes) = discover(cfg, &good_roots);
    let ctx = Ctx::new(cfg);
    let mut worktrees: Vec<Worktree> = found.iter().map(|f| classify(&ctx, f)).collect();

    if cfg.measure_size {
        let paths: Vec<PathBuf> = worktrees.iter().map(|w| w.path.clone()).collect();
        for (w, n) in worktrees.iter_mut().zip(allocated_all(&paths)) {
            w.size_bytes = Some(n);
        }
    }
    worktrees.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.path.cmp(&b.path)));

    let mut t = Totals {
        count: worktrees.len(),
        ..Default::default()
    };
    for w in &worktrees {
        let n = w.size_bytes.unwrap_or(0);
        if w.removable {
            t.removable_count += 1;
            t.removable_bytes += n;
        } else {
            t.blocked_count += 1;
            t.blocked_bytes += n;
        }
    }

    notes.extend(ctx.hosts.notes.iter().cloned());
    notes.extend(discover_notes);
    if let Err(e) = &ctx.procs {
        notes.push(format!(
            "Couldn't list running processes ({e}), so nothing is marked removable."
        ));
    }
    if cfg.measure_size && !worktrees.is_empty() {
        notes.push(SIZE_NOTE.into());
    }

    let now = now_secs();
    let report = ScanReport {
        version: 1,
        scanned_at: now,
        scanned_at_iso: iso(now),
        roots: good_roots,
        recent_days: cfg.recent_days,
        worktrees,
        totals: t,
        notes,
    };
    let state = State::new(&cfg.state_dir);
    let _lock = state.try_lock()?;
    state.save_scan(&report)?;
    Ok(report)
}

/// Plain-language account of one worktree from the last scan.
pub fn explain(w: &Worktree) -> String {
    let mut s = String::new();
    let mut line = |x: String| {
        s.push_str(&x);
        s.push('\n');
    };
    line(format!("{}  {}", w.id, tilde(&w.path)));
    line(format!("  repo:    {}", tilde(&w.repo)));
    line(format!("  made by: {}", w.source));
    line(format!(
        "  branch:  {}",
        match (&w.branch, w.detached) {
            (Some(b), _) => b.clone(),
            (None, true) => format!("(detached at {})", &w.head[..w.head.len().min(10)]),
            _ => "(none)".into(),
        }
    ));
    if let Some(n) = w.size_bytes {
        line(format!("  size:    {} (allocated; shared blocks count again)", human(n)));
    }
    line(format!(
        "  merged:  {}",
        match (w.merged, &w.merged_how, &w.default_branch) {
            (Some(true), Some(how), Some(d)) => format!("yes, into {d} ({how})"),
            (Some(false), _, Some(d)) => format!("no, {} commit(s) not in {d}", w.ahead.unwrap_or(0)),
            _ => "unknown (no default branch found)".into(),
        }
    ));
    if let Some(t) = w.last_touched {
        line(format!("  touched: {}", iso(t)));
    }
    if w.removable {
        line("  verdict: removable. `git worktree remove` deletes the folder and its build \
              output; the branch and its commits stay in the repo."
            .into());
    } else {
        line("  verdict: kept, because:".into());
        for b in &w.blockers {
            line(format!("    - {b}"));
        }
    }
    for n in &w.notes {
        line(format!("  note:    {n}"));
    }
    for e in &w.errors {
        line(format!("  error:   {e}"));
    }
    s
}
