use crate::classify::{classify, Ctx};
use crate::config::Config;
use crate::discover::discover;
use crate::model::{Item, ScanReport, Totals, Worktree};
use crate::size::{measure_all, Known, Tree};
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

/// How many local snapshots Time Machine keeps on the data volume; 0 when it can't say.
/// `tmutil` waits for a system service and has been seen waiting for good, so it gets a
/// limit: this is a remark under the total, and no scan should stop for it.
fn local_snapshots() -> usize {
    let mut c = std::process::Command::new("tmutil");
    c.args(["listlocalsnapshots", "/System/Volumes/Data"]);
    crate::util::output_within(&mut c, std::time::Duration::from_secs(10))
        .map(|s| {
            s.lines().filter(|l| l.trim_start().starts_with("com.apple.TimeMachine.")).count()
        })
        .unwrap_or(0)
}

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
    let (found, discover_notes, prunable) = discover(cfg, &good_roots);
    let mut other_notes = notes.clone();
    other_notes.extend(discover_notes.iter().cloned());
    let ctx = Ctx::new(cfg);
    let now = now_secs();
    let known = Known::load(cfg, now);
    let mut worktrees: Vec<Worktree> = crate::util::each(&found, |f| classify(&ctx, f));

    if cfg.measure_size {
        let mut new: Vec<&mut Worktree> = Vec::new();
        for w in worktrees.iter_mut() {
            match known.of(&w.id, w.last_touched).filter(|_| !w.removable) {
                Some(s) => (w.size_bytes, w.sized_at, w.parts) = (Some(s.bytes), Some(s.at), s.parts),
                None => new.push(w),
            }
        }
        let paths: Vec<Tree> = new.iter().map(|w| Tree { path: w.path.clone(), frees: w.removable }).collect();
        for (w, m) in new.into_iter().zip(measure_all(&paths)) {
            w.size_bytes = Some(m.bytes);
            w.sized_at = Some(now);
            w.frees_bytes = m.frees;
            w.parts = m.parts;
        }
    }
    worktrees.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.path.cmp(&b.path)));
    let mut dev = crate::items::discover(
        &Config {
            build_roots: good_roots.clone(),
            ..cfg.clone()
        },
        &known,
    );

    let mut builds = crate::worktree_builds::discover(cfg, &worktrees);
    if cfg.measure_size {
        let mut new: Vec<&mut (Item, PathBuf)> = Vec::new();
        for b in builds.iter_mut() {
            match known.of(&b.0.id, b.0.last_used).filter(|_| !b.0.blockers.is_empty()) {
                Some(s) => (b.0.size_bytes, b.0.sized_at) = (Some(s.bytes), Some(s.at)),
                None => new.push(b),
            }
        }
        let paths: Vec<Tree> = new.iter().map(|(i, p)| Tree { path: p.clone(), frees: i.blockers.is_empty() }).collect();
        for ((it, _), m) in new.into_iter().zip(measure_all(&paths)) {
            it.size_bytes = Some(m.bytes);
            it.sized_at = Some(now);
            it.frees_bytes = m.frees;
        }
        builds.retain(|(i, _)| i.size_bytes.unwrap_or(0) >= cfg.min_build_bytes);
    }
    for (mut it, _) in builds {
        it.removable = it.blockers.is_empty();
        dev.items.push(it);
    }
    // Who depends on each folder, by name. Shown, never decided by.
    let owners = if cfg.check_processes { crate::holders::Owners::load() } else { Default::default() };
    for w in worktrees.iter_mut() {
        w.holders = crate::holders::of(&ctx, &owners, &w.path);
    }
    for it in dev.items.iter_mut().filter(|i| i.kind == "build-dir" || i.kind == crate::worktree_builds::KIND) {
        if let Some(root) = it.path.as_deref().and_then(crate::holders::checkout) {
            it.holders = crate::holders::of(&ctx, &owners, &crate::util::canon(root));
        }
    }
    // The user's own "always keep" covers every kind of item that has a place on disk, and
    // so does a claim from a tool sparekit doesn't know.
    for it in dev.items.iter_mut() {
        if let Some(f) = ctx.claims.on_item(it) {
            it.blockers.insert(0, f);
            it.removable = false;
        }
        if let Some(k) = crate::settings::kept_item(cfg, it) {
            it.blockers.insert(0, crate::model::Fact::new("kept_by_you", &[("path", tilde(k))]));
            it.removable = false;
        }
        // Measured, and all or nearly all of it is shared with files that stay: removing it
        // costs a rebuild or an install and gives back next to nothing.
        if let (true, Some(frees), Some(size)) = (it.removable, it.frees_bytes, it.size_bytes) {
            if frees == 0 && size > 0 {
                it.blockers.push(crate::model::Fact::new("frees_nothing", &[]));
            } else if frees < size / 20 && frees < cfg.min_build_bytes {
                it.blockers.push(crate::model::Fact::new("frees_little", &[("bytes", crate::util::human(frees))]));
            }
            it.removable = it.blockers.is_empty();
        }
    }
    dev.items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.name.cmp(&b.name)));

    let mut proc_scope = crate::model::ProcScope::default();
    let processes = crate::procs::discover(cfg, &mut proc_scope);

    let mut processes = processes;
    // The project each thing belongs to: a checkout that is a worktree counts for its repo.
    let project = |p: &std::path::Path| -> Option<PathBuf> {
        let c = crate::util::canon(crate::holders::checkout(p)?);
        Some(worktrees.iter().find(|w| w.path == c).map(|w| w.repo.clone()).unwrap_or(c))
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
        s.project = s.cwd.as_deref().and_then(project);
        let mut it = s.as_item();
        crate::outcome::mark_item(&mut it);
        (s.blockers, s.stays) = (it.blockers, it.stays);
    }
    let mut t = Totals {
        count: worktrees.len() + dev.items.len(),
        ..Default::default()
    };
    for w in worktrees.iter_mut() {
        crate::outcome::mark_worktree(w, cfg.recent_days);
        *t.outcomes.entry(w.outcome.clone()).or_default() += 1;
    }
    for it in dev.items.iter_mut().chain(processes.iter_mut()) {
        debug_assert!(crate::items::KINDS.iter().any(|k| k.0 == it.kind), "{} isn't in KINDS, so nothing explains it", it.kind);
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
        Ok(p) => format!("Processes working inside a folder (lsof): {} checked", p.len()),
        Err(_) => "Processes working inside a folder (lsof): couldn't run".into(),
    });
    if cfg.recent_days > 0 {
        sources.push(format!(
            "Worktrees no host record covers count as held if touched in the last {} days",
            cfg.recent_days
        ));
    }
    if cfg.devices {
        let d = &dev.scope;
        sources.push(match d.simctl.as_str() {
            "read" => "iOS simulators and runtimes (xcrun simctl)".to_string(),
            "unavailable" => "iOS simulators and runtimes (xcrun simctl): couldn't read".to_string(),
            _ => "iOS simulators: not on this machine".to_string(),
        });
        let where_ = |p: &Option<PathBuf>, found: bool| match p {
            Some(p) if found => tilde(p),
            Some(p) => format!("{}, not on this machine", tilde(p)),
            None => "not set".into(),
        };
        sources.push(format!("Android emulators ({})", where_(&d.avd_home, d.avd_home_found)));
        sources.push(format!(
            "Android system images ({}/system-images)",
            where_(&d.android_sdk, d.android_sdk_found)
        ));
        for v in &d.vm_dirs {
            sources.push(format!(
                "{} VM disks ({}): {}",
                v.name,
                tilde(&v.path),
                if v.found { "measured, never removed" } else { "not on this machine" }
            ));
        }
        if cfg.device_days > 0 {
            sources.push(format!(
                "Simulators, emulators and runtimes used in the last {} days are kept",
                cfg.device_days
            ));
        }
    }

    if cfg.caches {
        let c = &dev.scope.caches;
        sources.push(match &c.xcode_dir {
            Some(x) if c.xcode_found => format!("Xcode's DerivedData and device support files ({})", tilde(x)),
            Some(x) => format!("Xcode's DerivedData ({}): not on this machine", tilde(x)),
            None => "Xcode's DerivedData: not set".into(),
        });
        sources.push(format!(
            "Build folders (node_modules, target, .build…) of {} MB or more in {} repo(s) under the folders above; the {} worked on in the last {} days keep theirs; kept too if a process works in the repo or git tracks anything in them",
            c.min_build_bytes / (1024 * 1024),
            c.repos_checked,
            c.repos_recent,
            c.build_stale_days
        ));
        sources.push(format!(
            "Build folders of {} MB or more inside the worktrees that stay: offered once nobody has worked there, and the session holding it has been quiet, for {} days",
            c.min_build_bytes / (1024 * 1024),
            c.worktree_build_days
        ));
        for d in &c.cache_dirs {
            sources.push(format!(
                "{} cache ({}): {}",
                d.name,
                tilde(&d.path),
                if d.found { "measured, never removed" } else { "not on this machine" }
            ));
        }
    }

    if cfg.caches {
        for d in &dev.scope.caches.tool_dirs {
            sources.push(format!(
                "{} ({}): {}",
                d.name,
                tilde(&d.path),
                if !d.found { "not on this machine" } else if d.name == "Xcode archives" { "measured, never removed" } else { "versions no project needs" }
            ));
        }
    }
    if cfg.ai {
        for d in &dev.scope.ai.dirs {
            sources.push(format!(
                "{} models or data ({}): {}",
                d.name,
                tilde(&d.path),
                if d.found { "read" } else { "not on this machine" }
            ));
        }
    }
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
    notes.extend(discover_notes);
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
        claude_sessions_running: ctx.hosts.claude_procs.len(),
        processes_checked: ctx.procs.as_ref().ok().map(Vec::len),
        recent_days: cfg.recent_days,
        devices: dev.scope.clone(),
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
            return Some(crate::procs::describe_en(&s.as_item(), true));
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
            return Some(crate::procs::describe_en(&s.as_item(), false));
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
        line(format!("  size:    {}{} (allocated; shared blocks count again)", human(n), frees_en(w.size_bytes, w.frees_bytes)));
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
    if !w.holders.is_empty() {
        line("  depends on it:".into());
        if let Some(m) = crate::holders::mixed_en(&w.holders) {
            line(format!("    {m}"));
        }
        for h in &w.holders {
            line(format!("    - {}", crate::holders::en(h)));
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
        if !w.parts.is_empty() {
            line("  made of:".into());
            for p in w.parts.iter().take(6) {
                line(format!("    - {} {}: {}", p.name, human(p.bytes), p.comes_back));
            }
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

/// What removing `w` deletes, what it keeps and what it costs. Every confirmation shows this.
pub fn removal_summary(w: &Worktree) -> String {
    let mut out = Vec::new();
    match w.size_bytes {
        Some(n) => out.push(format!("Deletes {}{} (counted on disk; shared blocks count again):", human(n), frees_en(w.size_bytes, w.frees_bytes))),
        None => out.push("Deletes the folder:".into()),
    }
    for p in w.parts.iter().take(6) {
        out.push(format!("  - {} {}: {}", p.name, human(p.bytes), p.comes_back));
    }
    if !w.ignored_other.is_empty() {
        let shown: Vec<&str> = w.ignored_other.iter().take(8).map(String::as_str).collect();
        let more = w.ignored_other.len().saturating_sub(shown.len());
        let list = format!(
            "{}{}",
            shown.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        );
        out.push(if w.keeps_copy {
            format!("  - git-ignored files that are not build output, copied out first (sparekit restore puts them back): {list}")
        } else {
            format!("  - git-ignored files that are not build output, gone for good: {list}")
        });
    }
    match &w.branch {
        Some(b) => out.push(format!(
            "Keeps: branch {b} with all its commits{}.",
            match (w.merged, &w.default_branch) {
                (Some(true), Some(d)) => format!(" (already in {d})"),
                (Some(false), Some(d)) => format!(" ({} not in {d})", w.ahead.unwrap_or(0)),
                _ => String::new(),
            }
        )),
        None => out.push("Keeps: every commit, since all are on the default branch.".into()),
    }
    out.push("Loses: no uncommitted work (sparekit only removes clean worktrees).".into());
    out.join("\n")
}
