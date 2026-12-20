use crate::classify::Ctx;
use crate::config::Config;
use crate::model::{Resource, ScanReport, Totals, Worktree};
use crate::size::Known;
use crate::state::State;
use crate::util::{canon, human, iso, now_secs, tilde};
use std::path::PathBuf;

pub const SIZE_NOTE: &str = "Sizes are allocated blocks. Blocks shared with other files \
(pnpm hard links, APFS clones) count again in each, so removing can free less than the sizes \
add up to. \"Frees at least\" leaves shared blocks out. A removal reports the free space it \
actually measured.";

/// `, frees at least 1.2 GB` when that is clearly less than the size; otherwise nothing.
pub fn frees_en(size: Option<u64>, frees: Option<u64>) -> String {
    match (size, frees) {
        (Some(s), Some(f)) if (f as f64) < s as f64 * 0.95 => format!(", frees at least {}", human(f)),
        _ => String::new(),
    }
}

use crate::platform::local_snapshots;

/// Find and classify every worktree under `roots`, and save the result as the last scan.
/// Only ids from this saved scan can be removed.
pub fn scan(cfg: &Config, roots: &[PathBuf]) -> Result<ScanReport, String> {
    // Every kind is judged by the same look at what is open, and lsof runs once.
    let _look = crate::hosts::one_look();
    let mut notes = Vec::new();
    let mut good_roots = Vec::new();
    for r in roots {
        if r.is_dir() {
            good_roots.push(canon(r));
        } else {
            notes.push(format!("{} isn't a folder; skipped.", r.display()));
        }
    }
    let ctx = Ctx::new(cfg);
    let now = now_secs();
    let known = Known::load(cfg, now);
    // Every provider through one door: worktrees first, then what reads them.
    let mut dev = crate::items::discover(
        &Config {
            build_roots: good_roots.clone(),
            ..cfg.clone()
        },
        &known,
        &ctx,
    );
    let prunable = dev.prunable;
    let mut other_notes = notes.clone();
    // Worktrees are listed apart, as the page and the CLI show them.
    let (worktrees, items): (Vec<Resource>, Vec<Resource>) = std::mem::take(&mut dev.items).into_iter().partition(|i| i.kind == "worktree");
    let mut worktrees: Vec<Worktree> = worktrees;
    worktrees.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.path.cmp(&b.path)));
    dev.items = items;
    // Processes come from their provider with the rest, and are stopped, not removed: a list
    // of their own.
    let proc_scope = std::mem::take(&mut dev.processes);
    let stops = |i: &Resource| crate::provider::kind(&i.kind).is_some_and(|k| k.action == crate::provider::Action::Stop);
    let (mut processes, items): (Vec<Resource>, Vec<Resource>) = std::mem::take(&mut dev.items).into_iter().partition(stops);
    dev.items = items;
    processes.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes).then(a.name.cmp(&b.name)));
    // Who depends on each folder, by name. Shown, never decided by.
    let owners = if cfg.check_processes { crate::holders::Owners::load() } else { Default::default() };
    for w in worktrees.iter_mut() {
        w.users = crate::holders::of(&ctx, &owners, w.dir());
    }
    for it in dev.items.iter_mut().filter(|i| i.kind == "build-dir" || i.kind == crate::worktree_builds::KIND) {
        if let Some(root) = it.path.as_deref().and_then(crate::holders::checkout) {
            it.users = crate::holders::of(&ctx, &owners, &crate::util::canon(root));
        }
    }
    // The user's own "always keep" covers every kind of item that has a place on disk, and
    // so does a claim from a tool sparekit doesn't know.
    let open = if cfg.check_processes { crate::hosts::open_files() } else { Ok(vec![]) };
    let facts = crate::checks::Facts { cfg, open: &open, claims: Some(&ctx.claims) };
    for it in dev.items.iter_mut() {
        crate::checks::ask_every(it, &facts);
        crate::evidence::settle_item(cfg, it, &open);
    }
    dev.items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.name.cmp(&b.name)));

    for it in processes.iter_mut() {
        crate::evidence::settle_item(cfg, it, &open);
    }
    // A worktree of a kind turned off: the user keeps it.
    for w in worktrees.iter_mut().filter(|w| cfg.off(&w.kind)) {
        let f = crate::model::Fact::new("kind_off", &[("kind", w.kind.clone())]);
        w.holdings.insert(0, f.clone());
        w.wt_mut().kept_by.push(f);
        w.removable = false;
    }
    reach_inside(cfg, &mut worktrees, &mut dev.items, &open);
    // The project each thing belongs to: a checkout that is a worktree counts for its repo.
    let project = |p: &std::path::Path| -> Option<PathBuf> {
        let c = crate::util::canon(crate::holders::checkout(p)?);
        Some(worktrees.iter().find(|w| w.dir() == c).map(|w| w.wt().repo.clone()).unwrap_or(c))
    };
    for it in dev.items.iter_mut().filter(|i| i.kind == "build-dir" || i.kind == crate::worktree_builds::KIND) {
        it.project = it.path.as_deref().and_then(project);
    }
    for it in processes.iter_mut() {
        let cwd = it.facts.iter().find(|f| f.code == "proc_cwd").and_then(|f| f.args.get("path")).map(PathBuf::from);
        it.project = cwd.as_deref().and_then(project);
    }
    let mut sessions = if cfg.measure_size { crate::procs::sessions(cfg) } else { vec![] };
    for s in sessions.iter_mut() {
        s.project = s.ses().cwd.as_deref().and_then(project);
        // A session is a resource like the rest: what was asked about it, and the verdict.
        crate::evidence::settle_item(cfg, s, &open);
        crate::outcome::mark_item(s);
    }
    // Only now, once everything is decided, rows of kinds the user turned off are left out:
    // they still kept what holds them.
    worktrees.retain(|w| !cfg.off(&w.kind));
    dev.items.retain(|i| !cfg.off(&i.kind));
    processes.retain(|i| !cfg.off(&i.kind));
    sessions.retain(|i| !cfg.off(&i.kind));
    let mut t = Totals {
        count: worktrees.len() + dev.items.len(),
        ..Default::default()
    };
    for w in worktrees.iter_mut() {
        crate::outcome::mark_worktree(w, cfg.recent_days);
        *t.outcomes.entry(w.outcome.clone()).or_default() += 1;
    }
    for it in dev.items.iter_mut().chain(processes.iter_mut()) {
        debug_assert!(
            crate::provider::kind(&it.kind).is_some(),
            "{} comes from no provider",
            it.kind
        );
        crate::outcome::mark_item(it);
        *t.outcomes.entry(it.outcome.clone()).or_default() += 1;
    }
    let all = worktrees
        .iter()
        .map(|w| {
            // Its build folders are items of their own: count them once, there.
            let listed: u64 =
                dev.items.iter().filter(|i| i.in_worktree.as_ref() == Some(&w.id)).filter_map(|i| i.size_bytes).sum();
            (w.removable, w.size_bytes.map(|n| n.saturating_sub(listed)), w.frees_bytes)
        })
        .chain(dev.items.iter().map(|i| (i.removable, i.size_bytes, i.frees_bytes)));
    for (removable, size, frees) in all {
        let n = size.unwrap_or(0);
        if removable {
            t.removable_count += 1;
            t.removable_bytes += n;
            // One that couldn't be measured adds nothing: the total stays a lower bound.
            if let Some(f) = frees {
                *t.removable_frees_bytes.get_or_insert(0) += f;
            }
        } else {
            t.blocked_count += 1;
            t.blocked_bytes += n;
        }
    }

    let mut sources = Vec::new();
    let shown: Vec<String> = good_roots.iter().map(|r| tilde(r)).collect();
    sources.push(format!(
        "Git repos under {} (up to 6 folders deep; skips node_modules, target, build and hidden folders), and the worktrees each repo lists that sit under those folders",
        shown.join(", ")
    ));
    for (name, d) in &cfg.agent_dirs {
        sources.push(format!(
            "{name} worktrees ({}): {}",
            tilde(d),
            if d.is_dir() { "searched" } else { "not on this machine" }
        ));
    }
    sources.extend(ctx.hosts.sources.iter().cloned());
    sources.push(match &ctx.procs {
        Ok(p) => format!("Processes working inside a folder ({}): {} checked", crate::platform::LISTS_OPEN, p.len()),
        Err(_) => format!("Processes working inside a folder ({}): couldn't run", crate::platform::LISTS_OPEN),
    });
    if cfg.recent_days > 0 {
        sources.push(format!(
            "Worktrees no host record covers count as held if touched in the last {} days",
            cfg.recent_days
        ));
    }
    // What every provider looked at, in its own words.
    sources.extend(dev.sources.iter().map(|s| s.en.clone()));
    if cfg.processes {
        sources.push(match proc_scope.state.as_str() {
            "read" => format!("Running processes ({} checked): emulators and simulators, and dev servers, MCP servers and agents' shells whose starter has ended", proc_scope.checked),
            _ => "Running processes: couldn't read".into(),
        });
    }

    notes.extend(ctx.hosts.notes.iter().cloned());
    for f in &ctx.claims.unread {
        notes.push(format!(
            "Couldn't read the claim file {}: it may name anything, so nothing with a place on disk is offered for removal until it is fixed or taken away.",
            f.args.get("file").map(String::as_str).unwrap_or("")
        ));
    }
    if ctx.claims.count() > 0 || ctx.claims.expired > 0 {
        sources.push(format!(
            "Claims from other tools ({}): {} in force, {} past their time",
            tilde(&ctx.claims.dir),
            ctx.claims.count(),
            ctx.claims.expired
        ));
    }
    notes.extend(dev.notes.iter().cloned());
    other_notes.extend(dev.notes.iter().cloned());
    if prunable > 0 {
        notes.push(format!(
            "{prunable} worktree record(s) point at folders that no longer exist \
             (`git worktree prune` cleans them; they take no space)."
        ));
    }
    let scope = crate::model::Scope {
        roots: good_roots.clone(),
        agent_dirs: cfg
            .agent_dirs
            .iter()
            .map(|(n, d)| crate::model::AgentDir {
                name: n.clone(),
                path: d.clone(),
                found: d.is_dir(),
            })
            .collect(),
        desktop: ctx.hosts.desktop.clone(),
        chats: ctx.hosts.chats.clone(),
        claims: crate::model::ClaimScope {
            dir: ctx.claims.dir.clone(),
            active: ctx.claims.count(),
            expired: ctx.claims.expired,
            unread: ctx.claims.unread.len(),
        },
        claude_sessions_dir: cfg.claude_sessions_dir.clone(),
        claude_sessions_running: crate::records::running(&ctx.hosts),
        processes_checked: ctx.procs.as_ref().ok().map(Vec::len),
        recent_days: cfg.recent_days,
        sources: dev.sources.clone(),
        processes: proc_scope,
    };
    if let Err(e) = &ctx.procs {
        notes.push(format!(
            "Couldn't list running processes ({e}), so nothing is marked removable."
        ));
    }
    if cfg.measure_size && !worktrees.is_empty() {
        notes.push(SIZE_NOTE.into());
    }

    let local_snapshots = if cfg.measure_size { local_snapshots() } else { 0 };
    if local_snapshots > 0 {
        notes.push(format!(
            "Time Machine keeps {local_snapshots} local snapshot(s) on this disk: space of files \
             deleted after one was taken comes back only when macOS deletes it, usually within a day."
        ));
    }

    let now = now_secs();
    let report = ScanReport {
        version: crate::model::REPORT_VERSION,
        machine: crate::util::machine(),
        scanned_at: now,
        scanned_at_iso: iso(now),
        roots: good_roots,
        recent_days: cfg.recent_days,
        save_limit_bytes: cfg.save_limit_bytes,
        rules: cfg.rules.clone(),
        keep: cfg.keep.clone(),
        skipped: cfg.skipped.clone(),
        kinds_off: cfg.skip_kinds.clone(),
        local_files: cfg.local_files.clone(),
        settings_file: cfg.live.then(|| crate::settings::path(&cfg.state_dir)),
        settings_error: cfg.settings_error.clone(),
        worktrees,
        items: dev.items,
        processes,
        sessions,
        totals: t,
        sources,
        scope,
        notes,
        prunable,
        local_snapshots,
        other_notes,
    };
    let state = State::new(&cfg.state_dir);
    let _lock = state.try_lock()?;
    state.save_scan(&report)?;
    Ok(report)
}

impl ScanReport {
    /// More than one thing in this scan has the id: asking for it doesn't say which.
    pub fn shared_id(&self, id: &str) -> bool {
        let ids = self.worktrees.iter().map(|w| &w.id).chain(self.items.iter().chain(&self.processes).map(|i| &i.id));
        ids.chain(self.sessions.iter().map(|s| &s.id)).filter(|i| i.as_str() == id).count() > 1
    }

    /// The account `explain` gives for an id of this scan, worktree or other item.
    pub fn explain_id(&self, id: &str) -> Option<String> {
        if let Some(w) = self.worktrees.iter().find(|w| w.id == id) {
            return Some(explain(w));
        }
        if let Some(p) = self.processes.iter().find(|i| i.id == id) {
            return Some(crate::procs::describe_en(p, true));
        }
        if let Some(s) = self.sessions.iter().find(|s| !s.id.is_empty() && s.id == id) {
            return Some(crate::procs::describe_en(&s.clone(), true));
        }
        self.items.iter().find(|i| i.id == id).map(crate::items::explain_item)
    }

    /// What removing this id costs, as every confirmation shows it.
    pub fn summary_id(&self, id: &str) -> Option<String> {
        if let Some(w) = self.worktrees.iter().find(|w| w.id == id) {
            return Some(removal_summary(w));
        }
        if let Some(p) = self.processes.iter().find(|i| i.id == id) {
            return Some(crate::procs::describe_en(p, false));
        }
        if let Some(s) = self.sessions.iter().find(|s| !s.id.is_empty() && s.id == id) {
            return Some(crate::procs::describe_en(&s.clone(), false));
        }
        self.items.iter().find(|i| i.id == id).map(crate::items::item_summary)
    }
}

/// Plain-language account of one worktree from the last scan.
pub fn explain(w: &Worktree) -> String {
    let mut s = String::new();
    let mut line = |x: String| {
        s.push_str(&x);
        s.push('\n');
    };
    line(format!("{}  {}", w.id, tilde(w.dir())));
    line(format!("  repo:    {}", tilde(&w.wt().repo)));
    line(format!("  made by: {}", w.wt().source));
    line(format!(
        "  branch:  {}",
        match (&w.wt().branch, w.wt().detached) {
            (Some(b), _) => b.clone(),
            (None, true) => format!("(detached at {})", &w.wt().head[..w.wt().head.len().min(10)]),
            _ => "(none)".into(),
        }
    ));
    if let Some(n) = w.size_bytes {
        line(format!("  size:    {}{} (allocated; shared blocks count again)", human(n), frees_en(w.size_bytes, w.frees_bytes)));
    }
    line(format!(
        "  merged:  {}",
        match (w.wt().merged, &w.wt().merged_how, &w.wt().default_branch) {
            (Some(true), Some(how), Some(d)) => format!("yes, into {d} ({how})"),
            (Some(false), _, Some(d)) => format!("no, {} commit(s) not in {d}", w.wt().ahead.unwrap_or(0)),
            _ => "unknown (no default branch found)".into(),
        }
    ));
    if let Some(t) = w.wt().last_touched {
        line(format!("  touched: {}", iso(t)));
    }
    if !w.users.is_empty() {
        line("  depends on it:".into());
        if let Some(m) = crate::holders::mixed_en(&w.users) {
            line(format!("    {m}"));
        }
        for h in &w.users {
            line(format!("    - {}", crate::holders::en(h)));
        }
    }
    if !w.evidence.is_empty() {
        line("  checked:".into());
        for c in &w.evidence {
            line(format!("    - {}", crate::evidence::en(c)));
        }
    }
    if w.removable {
        line("  verdict: removable.".into());
        for l in removal_summary(w).lines() {
            line(format!("  {l}"));
        }
    } else {
        line("  verdict: kept, because:".into());
        for b in w.why() {
            line(format!("    - {b}"));
        }
        if !w.wt().parts.is_empty() {
            line("  made of:".into());
            for p in w.wt().parts.iter().take(6) {
                line(format!("    - {} {}: {}", p.name, human(p.bytes), p.comes_back));
            }
        }
    }
    for n in &w.wt().notes {
        line(format!("  note:    {n}"));
    }
    for e in &w.errors {
        line(format!("  error:   {e}"));
    }
    s
}

/// What removing `w` deletes, what it keeps and what it costs. Every confirmation shows this.
pub fn removal_summary(w: &Worktree) -> String {
    let mut out = Vec::new();
    match w.size_bytes {
        Some(n) => out.push(format!("Deletes {}{} (counted on disk; shared blocks count again):", human(n), frees_en(w.size_bytes, w.frees_bytes))),
        None => out.push("Deletes the folder:".into()),
    }
    for p in w.wt().parts.iter().take(6) {
        out.push(format!("  - {} {}: {}", p.name, human(p.bytes), p.comes_back));
    }
    if !w.wt().ignored_other.is_empty() {
        let shown: Vec<&str> = w.wt().ignored_other.iter().take(8).map(String::as_str).collect();
        let more = w.wt().ignored_other.len().saturating_sub(shown.len());
        let list = format!(
            "{}{}",
            shown.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        );
        out.push(if w.wt().keeps_copy {
            format!("  - git-ignored files that are not build output, copied out first (sparekit restore puts them back): {list}")
        } else {
            format!("  - git-ignored files that are not build output, gone for good: {list}")
        });
    }
    match &w.wt().branch {
        Some(b) => out.push(format!(
            "Keeps: branch {b} with all its commits{}.",
            match (w.wt().merged, &w.wt().default_branch) {
                (Some(true), Some(d)) => format!(" (already in {d})"),
                (Some(false), Some(d)) => format!(" ({} not in {d})", w.wt().ahead.unwrap_or(0)),
                _ => String::new(),
            }
        )),
        None => out.push("Keeps: every commit, since all are on the default branch.".into()),
    }
    out.push("Loses: no uncommitted work (sparekit only removes clean worktrees).".into());
    out.join("\n")
}

/// What removing a folder reaches: every resource found inside it. One inside that stays
/// keeps the folder too, and one that couldn't be checked leaves it unknown: an action goes
/// only when all it reaches passed its checks.
fn reach_inside(
    cfg: &Config,
    worktrees: &mut [crate::model::Worktree],
    items: &mut [crate::model::Resource],
    open: &Result<Vec<crate::hosts::CwdProc>, String>,
) {
    struct Inner {
        id: String,
        path: PathBuf,
        removable: bool,
        unknown: bool,
        /// Its kind, when the user turned it off.
        off: Option<String>,
    }
    let inner: Vec<Inner> = worktrees
        .iter()
        .map(|w| (w, crate::outcome::of_worktree(w)))
        .chain(items.iter().map(|i| (i, crate::outcome::of_item(i))))
        .filter_map(|(r, o)| Some(Inner { id: r.id.clone(), path: r.path.clone()?, removable: r.removable, unknown: o == "missing", off: cfg.off(&r.kind).then(|| r.kind.clone()) }))
        .collect();
    let judge = |r: &mut crate::model::Resource, is_item: bool| {
        let Some(outer) = r.path.clone() else { return };
        let inside: Vec<&Inner> = inner.iter().filter(|i| i.id != r.id && i.path != outer && i.path.starts_with(&outer)).collect();
        if inside.is_empty() {
            return;
        }
        r.reach.get_or_insert_with(Default::default).inside = inside.iter().map(|i| i.id.clone()).collect();
        // A kind turned off inside it is said even when something else keeps it: it is why
        // its rows aren't listed.
        let off = inside.iter().find(|i| i.off.is_some());
        if !r.removable && off.is_none() {
            return;
        }
        let f = match off {
            Some(i) => crate::model::Fact::new("reach_off", &[("path", tilde(&i.path)), ("kind", i.off.clone().unwrap_or_default())]),
            None => {
                let Some(kept) = inside.iter().find(|i| !i.removable) else { return };
                let code = if kept.unknown { "reach_unknown" } else { "reach_kept" };
                crate::model::Fact::new(code, &[("path", tilde(&kept.path))])
            }
        };
        r.holdings.push(f.clone());
        r.removable = false;
        if is_item {
            crate::evidence::settle_item(cfg, r, open);
        } else if let Some(w) = r.worktree.as_mut() {
            w.kept_by.push(f);
        }
    };
    for w in worktrees.iter_mut() {
        judge(w, false);
    }
    for it in items.iter_mut() {
        judge(it, true);
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;
    use crate::model::{Fact, Method};

    fn item(path: &str, holdings: &[&str]) -> Resource {
        let mut it = Resource {
            id: path.into(),
            kind: "build-dir".into(),
            path: Some(path.into()),
            method: Method::Trash,
            holdings: holdings.iter().map(|c| Fact::new(c, &[])).collect(),
            removable: holdings.is_empty(),
            ..Default::default()
        };
        it.looked_at(&["proc_inside", "recent", "work"]);
        it
    }

    /// A folder whose removal would take something kept inside it with it is kept too.
    #[test]
    fn a_folder_with_a_kept_resource_inside_is_kept() {
        let cfg = Config::isolated("/nonexistent".into()).holding_in("/nonexistent/held");
        let open = Ok(vec![]);
        let mut items = vec![item("/w/a", &[]), item("/w/a/b", &["kept_by_you"]), item("/w/c", &[]), item("/w/c/d", &[])];
        for it in items.iter_mut() {
            crate::evidence::settle_item(&cfg, it, &open);
        }
        reach_inside(&cfg, &mut [], &mut items, &open);
        assert!(!items[0].removable && items[0].holdings.iter().any(|b| b.code == "reach_kept"), "{:?}", items[0].holdings);
        assert_eq!(items[0].reach.as_ref().unwrap().inside, ["/w/a/b"]);
        assert!(items[2].removable, "what is inside is offered too: {:?}", items[2].holdings);
        // One inside that couldn't be checked leaves it unknown.
        let mut items = vec![item("/w/a", &[]), item("/w/a/b", &["open_unknown"])];
        for it in items.iter_mut() {
            crate::evidence::settle_item(&cfg, it, &open);
        }
        reach_inside(&cfg, &mut [], &mut items, &open);
        assert_eq!(crate::outcome::of_item(&items[0]), "missing", "{:?}", items[0].holdings);
    }
}
