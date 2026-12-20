//! The modules view: every provider, check, holder and kind, and the platform, with what
//! each declares in the code and how it did in the last scan
//! ([interface.md](../../../docs/interface.md#the-modules-view)). It is there for the
//! failures that break toward keeping and so stay quiet: records that changed format keep
//! everything, a source that moved finds nothing, a check that can't look offers nothing.
//!
//! What a module did is in the report (`modules`); what it declares is read here from the
//! declarations themselves, so nothing can fall behind the code. Nothing here changes a
//! module.

use crate::checks::{Applies, CheckDecl};
use crate::model::{Method, Resource, ScanReport};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How every module did in one scan.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Modules {
    pub providers: Vec<ProviderRun>,
    pub checks: Vec<CheckRun>,
    pub holders: Vec<HolderRun>,
    pub platform: PlatformRun,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProviderRun {
    pub id: String,
    /// `ran`, `off` (the user's settings turned its part off) or `waiting` (what it reads
    /// of another provider wasn't there).
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    /// Its sources: read, not on this machine, and the ones it couldn't read, in words.
    pub read: usize,
    pub absent: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CheckRun {
    pub id: String,
    /// Resources it was asked of and answered for, those it found a holding on, and those
    /// it couldn't look at.
    pub answered: usize,
    pub found: usize,
    pub unread: usize,
    /// Not asked, since something else already keeps it, or turned off by the settings.
    pub skipped: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct HolderRun {
    pub id: String,
    pub records: Vec<RecordRun>,
    /// Processes under its running sessions, by what they are to it.
    pub own: usize,
    pub asked: usize,
    pub unknown: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RecordRun {
    /// sessions, leases, chats or open.
    pub what: String,
    /// read, absent or unread.
    pub state: String,
    /// For unread: closed, broken, version or elsewhere.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub how: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The states read from them.
    pub states: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PlatformRun {
    pub os: String,
    /// Every method, and whether this system can carry it out, with why not.
    pub methods: Vec<(String, String)>,
}

/// One place of records, as reading it went: what the modules view needs of `hosts`.
#[derive(Clone, Debug, Default)]
pub struct Looked {
    pub holder: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    pub state: &'static str,
    pub how: &'static str,
    pub version: String,
    pub states: usize,
}

/// A source that was there and couldn't be read: the provider didn't do its work.
pub fn source_failed(code: &str) -> bool {
    code.ends_with("Fail") || code.ends_with("_unavailable")
}

fn source_absent(code: &str) -> bool {
    code.ends_with("Missing") || code.ends_with("_off")
}

impl ProviderRun {
    pub fn broken(&self) -> bool {
        !self.failed.is_empty()
    }
}
impl CheckRun {
    pub fn broken(&self) -> bool {
        self.unread > 0
    }
}
impl HolderRun {
    pub fn broken(&self) -> bool {
        self.records.iter().any(|r| r.state == "unread")
    }
}

fn every(r: &ScanReport) -> impl Iterator<Item = &Resource> {
    r.worktrees.iter().chain(&r.items).chain(&r.processes).chain(&r.sessions)
}

/// How each check did over every resource it was asked of.
fn check_run(c: &CheckDecl, r: &ScanReport) -> CheckRun {
    let mut run = CheckRun { id: c.id.into(), ..Default::default() };
    for x in every(r) {
        let Some(kind) = crate::provider::kind(&x.kind) else { continue };
        if !c.applies_to(kind) {
            continue;
        }
        let answers: Vec<_> = x.evidence.iter().filter(|a| a.q == c.question).collect();
        if answers.is_empty() {
            continue;
        }
        if answers.iter().any(|a| a.state == "unread") {
            run.unread += 1;
        } else if answers.iter().all(|a| matches!(a.state.as_str(), "read" | "absent")) {
            run.answered += 1;
        } else {
            run.skipped += 1;
        }
        if x.holdings.iter().any(|h| c.finds(&h.code).is_some()) {
            run.found += 1;
        }
    }
    run
}

/// What this scan's modules did. `ran`: each provider that ran, with how long it took.
pub fn of_scan(cfg: &crate::config::Config, ran: &[(String, u64)], looked: &[Looked], r: &ScanReport) -> Modules {
    let providers = crate::provider::ALL
        .iter()
        .map(|p| {
            let mine: Vec<_> = r.scope.sources.iter().filter(|s| s.by == p.id).collect();
            let ms = ran.iter().find(|(id, _)| id == p.id).map(|x| x.1);
            ProviderRun {
                id: p.id.into(),
                state: if ms.is_some() { "ran" } else if (p.on)(cfg) { "waiting" } else { "off" }.into(),
                ms,
                read: mine.iter().filter(|s| !source_failed(&s.code) && !source_absent(&s.code)).count(),
                absent: mine.iter().filter(|s| source_absent(&s.code)).count(),
                failed: mine.iter().filter(|s| source_failed(&s.code)).map(|s| s.en.clone()).collect(),
            }
        })
        .collect();
    let holders = crate::holders::ALL
        .iter()
        .map(|h| {
            let mut run = HolderRun {
                id: h.id.into(),
                records: looked
                    .iter()
                    .filter(|l| l.holder == h.id)
                    .map(|l| RecordRun { what: l.what.into(), state: l.state.into(), how: l.how.into(), version: l.version.clone(), states: l.states })
                    .collect(),
                ..Default::default()
            };
            for s in &r.sessions {
                let Some(reach) = &s.reach else { continue };
                let head = reach.processes.iter().find(|p| p.role == "session").map(|p| p.name.as_str()).unwrap_or_default();
                if !h.programs.contains(&head) {
                    continue;
                }
                for p in &reach.processes {
                    match p.role.as_str() {
                        "own" => run.own += 1,
                        "asked" => run.asked += 1,
                        "unknown" => run.unknown += 1,
                        _ => {}
                    }
                }
            }
            run
        })
        .collect();
    let methods = Method::ALL
        .iter()
        .map(|m| {
            let why = match crate::platform::can(*m) {
                crate::platform::Can::Yes => String::new(),
                crate::platform::Can::No(why) => why.to_string(),
            };
            (m.as_str().to_string(), why)
        })
        .collect();
    Modules {
        providers,
        checks: crate::checks::ALL.iter().map(|c| check_run(c, r)).collect(),
        holders,
        platform: PlatformRun { os: crate::platform::OS.into(), methods },
    }
}

/// What every module declares, for the page and `sparekit modules`: read from the code.
pub fn declared(cfg: &crate::config::Config) -> Value {
    let kinds: Vec<Value> = crate::provider::kinds()
        .map(|k| {
            let checks: Vec<&str> = crate::checks::ALL.iter().filter(|c| c.applies_to(k)).map(|c| c.id).collect();
            json!({
                "id": k.id, "name": k.name, "action": k.action.as_str(), "checks": checks,
                "loses": k.loses, "comes_back": k.comes_back, "gone": k.gone,
                "frees": if k.action == crate::provider::Action::Stop || k.id == "proc-session" { "memory" } else { "disk" },
                "on": !cfg.skip_kinds.iter().any(|s| s == k.id),
            })
        })
        .collect();
    let providers: Vec<Value> = crate::provider::ALL
        .iter()
        .map(|p| json!({"id": p.id, "kinds": p.kinds.iter().map(|k| k.id).collect::<Vec<_>>(), "needs": p.needs, "on": (p.on)(cfg)}))
        .collect();
    let checks: Vec<Value> = crate::checks::ALL
        .iter()
        .map(|c| {
            let finds: Vec<Value> = c.finds.iter().map(|(code, t)| json!([code, format!("{t:?}").to_lowercase()])).collect();
            json!({"id": c.id, "applies": if matches!(c.applies, Applies::Every) { "every" } else { "chosen" }, "question": c.question, "finds": finds})
        })
        .collect();
    let holders: Vec<Value> = crate::holders::ALL
        .iter()
        .map(|h| {
            let records: Vec<Value> = h.records.iter().map(|r| json!({"what": r.what, "home": r.home})).collect();
            json!({"id": h.id, "name": h.name, "programs": h.programs, "apps": h.apps, "records": records, "tells_children": h.child.is_some()})
        })
        .collect();
    json!({"kinds": kinds, "providers": providers, "checks": checks, "holders": holders, "platform": {"os": crate::platform::OS}})
}

/// The modules that didn't do their work, one line each in English: what the CLI prints
/// first and the MCP result names.
pub fn broken_en(m: &Modules) -> Vec<String> {
    let mut out = vec![];
    for h in m.holders.iter().filter(|h| h.broken()) {
        let name = crate::holders::ALL.iter().find(|x| x.id == h.id).map(|x| x.name).unwrap_or(&h.id);
        for r in h.records.iter().filter(|r| r.state == "unread") {
            let how = if r.how.is_empty() { "unreadable".to_string() } else { r.how.clone() };
            out.push(format!("{name}'s {} records couldn't be read ({how}): nothing they could name is offered", r.what));
        }
    }
    for p in m.providers.iter().filter(|p| p.broken()) {
        for f in &p.failed {
            out.push(format!("provider {}: {f}; nothing it would find from there is offered", p.id));
        }
    }
    for c in m.checks.iter().filter(|c| c.broken()) {
        out.push(format!("check {} couldn't look at {} resource(s): they stay", c.id, c.unread));
    }
    for (method, why) in m.platform.methods.iter().filter(|(_, w)| !w.is_empty()) {
        out.push(format!("{} can't carry out {method} here ({why}): what it would remove is shown only", m.platform.os));
    }
    out
}

/// The view `sparekit modules` prints: every module with its declaration and its last run,
/// the ones that didn't do their work first in each list and marked `!`.
pub fn view_en(cfg: &crate::config::Config, m: &Modules, r: &ScanReport) -> String {
    let mut out = vec![];
    let broken = broken_en(m);
    if broken.is_empty() {
        out.push("Every module did its work in the last scan.".to_string());
    } else {
        out.push(format!("{} module(s) didn't do their work in the last scan:", broken.len()));
        out.extend(broken.iter().map(|b| format!("  ! {b}")));
    }
    let mark = |b: bool| if b { "!" } else { " " };

    out.push("\nHolders".into());
    let mut hs: Vec<&HolderRun> = m.holders.iter().collect();
    hs.sort_by_key(|h| !h.broken());
    for h in hs {
        let decl = crate::holders::ALL.iter().find(|x| x.id == h.id);
        let records: Vec<String> = h
            .records
            .iter()
            .map(|r| {
                let how = if r.how.is_empty() { String::new() } else { format!(" ({})", r.how) };
                format!("{} {}{how}, {} state(s)", r.what, r.state, r.states)
            })
            .collect();
        out.push(format!(
            "{} {:<14} programs {}; records: {}; under its sessions {} own, {} asked, {} unknown",
            mark(h.broken()),
            h.id,
            decl.map(|d| d.programs.iter().chain(d.apps).copied().collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            if records.is_empty() { "none".into() } else { records.join("; ") },
            h.own,
            h.asked,
            h.unknown
        ));
    }

    out.push("\nProviders".into());
    let mut ps: Vec<&ProviderRun> = m.providers.iter().collect();
    ps.sort_by_key(|p| !p.broken());
    for p in ps {
        let kinds = crate::provider::ALL.iter().find(|x| x.id == p.id).map(|x| x.kinds.iter().map(|k| k.id).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let ms = p.ms.map(|ms| format!(" in {ms} ms")).unwrap_or_default();
        let failed = if p.failed.is_empty() { String::new() } else { format!("; couldn't read: {}", p.failed.join("; ")) };
        let sources = if p.read + p.absent + p.failed.len() == 0 { String::new() } else { format!(": {} source(s) read, {} not on this machine", p.read, p.absent) };
        out.push(format!("{} {:<16} {}{ms}{sources}{failed}; kinds: {kinds}", mark(p.broken()), p.id, p.state));
    }

    out.push("\nChecks".into());
    let mut cs: Vec<&CheckRun> = m.checks.iter().collect();
    cs.sort_by_key(|c| !c.broken());
    for c in cs {
        let decl = crate::checks::ALL.iter().find(|x| x.id == c.id);
        let applies = decl.map(|d| if matches!(d.applies, Applies::Every) { "every resource" } else { "the kinds that choose it" }).unwrap_or_default();
        let finds = decl.map(|d| d.finds.iter().map(|(code, _)| *code).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        out.push(format!(
            "{} {:<18} asked of {applies}; answered {}, found a holding on {}, couldn't look at {}, not needed {}; finds: {}",
            mark(c.broken()),
            c.id,
            c.answered,
            c.found,
            c.unread,
            c.skipped,
            if finds.is_empty() { "-".into() } else { finds }
        ));
    }

    out.push("\nKinds".into());
    for k in crate::provider::kinds() {
        let mine: Vec<&Resource> = every(r).filter(|x| x.kind == k.id).collect();
        let offered = mine.iter().filter(|x| x.removable).count();
        let off = cfg.skip_kinds.iter().any(|s| s == k.id);
        out.push(format!(
            "  {:<22} {}{}: {} found, {} offered, {} stay",
            k.id,
            k.action.as_str(),
            if off { " (turned off)" } else { "" },
            mine.len(),
            offered,
            mine.len() - offered
        ));
    }

    out.push(format!("\nPlatform: {}", m.platform.os));
    for (method, why) in &m.platform.methods {
        out.push(format!("{} {method}: {}", mark(!why.is_empty()), if why.is_empty() { "can".to_string() } else { format!("can't ({why})") }));
    }
    out.push("\nNothing here changes a module: a kind's switch and the thresholds are in `sparekit rules`, the page and the app.".into());
    out.join("\n")
}

#[cfg(test)]
mod tests {
    /// What the page and `sparekit modules` are given names every module the code has, so
    /// the view can't leave one out.
    #[test]
    fn the_declarations_name_every_module() {
        let d = super::declared(&crate::config::Config::isolated(std::env::temp_dir().join("sparekit-modules-test")));
        let ids = |l: &str| -> Vec<String> { d[l].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect() };
        assert_eq!(ids("providers"), crate::provider::ALL.iter().map(|p| p.id).collect::<Vec<_>>());
        assert_eq!(ids("checks"), crate::checks::ALL.iter().map(|c| c.id).collect::<Vec<_>>());
        assert_eq!(ids("holders"), crate::holders::ALL.iter().map(|h| h.id).collect::<Vec<_>>());
        assert_eq!(ids("kinds"), crate::provider::kinds().map(|k| k.id).collect::<Vec<_>>());
        assert_eq!(crate::model::Method::ALL.len(), 8, "the interface test counts the platform's methods");
    }
}
