//! What every interface says of a resource, in English: its answer, its holdings, what is
//! lost, how it comes back, what can't, and what its action reaches. The CLI's scan and the
//! MCP server's result build each resource's line here, from the report alone, so the two
//! can't say it differently; the page builds the same from the same fields in its own
//! languages ([interface.md](../../../docs/interface.md#what-every-interface-says-of-a-resource)).

use crate::items::{fact_en, kind_en};
use crate::model::{Resource, ScanReport};
use crate::util::{human, human_mem, tilde};

/// The facts that say how to do it oneself, with the tool's own way: shown with a resource
/// that is yours to decide.
const WAYS: &[&str] = &["cache_cmd", "cache_nocmd", "vm_shrink", "archive_hint"];

/// One resource as every interface says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub id: String,
    /// `can go`, `kept`, `couldn't check` or `yours to decide`: the four answers.
    pub answer: &'static str,
    /// Its holdings, the one that decides first.
    pub holdings: Vec<String>,
    /// For what is yours to decide: the tool's own way, where there is one.
    pub way: Vec<String>,
    pub lost: Vec<String>,
    pub back: String,
    pub gone: Vec<String>,
    /// What its action reaches besides itself: what goes with it, the processes a stop ends.
    pub reaches: Vec<String>,
    /// `disk` or `memory`.
    pub frees: String,
}

/// The four answers, as every interface names them.
pub fn answer_en(outcome: &str, removable: bool) -> &'static str {
    match outcome {
        _ if removable => "can go",
        "missing" => "couldn't check",
        "review" => "yours to decide",
        _ => "kept",
    }
}

/// What the report says of `r`, in English.
pub fn of(r: &Resource, all: &ScanReport) -> Said {
    let named = |id: &str| {
        let every = all.worktrees.iter().chain(&all.items).chain(&all.processes).chain(&all.sessions);
        every.clone().find(|x| x.id == id).map(|x| x.name.clone()).unwrap_or_else(|| id.to_string())
    };
    let mut reaches: Vec<String> = vec![];
    if let Some(reach) = &r.reach {
        reaches.extend(reach.inside.iter().map(|id| named(id)));
        reaches.extend(reach.processes.iter().filter(|p| p.role != "session").map(|p| p.name.clone()));
    }
    // A worktree's build folders go with it.
    if r.worktree.is_some() {
        reaches.extend(r.wt().parts.iter().filter(|p| p.name != "other files").map(|p| p.name.clone()));
    }
    // Its build folders the scan also lists on their own, unless the parts named them already.
    let parts: Vec<&str> = r.worktree.as_ref().map(|_| r.wt().parts.iter().map(|p| p.name.as_str()).collect()).unwrap_or_default();
    reaches.extend(
        all.items
            .iter()
            .filter(|b| b.in_worktree.as_deref() == Some(r.id.as_str()))
            .filter(|b| !parts.iter().any(|p| b.name == *p || b.name.ends_with(&format!("/{p}"))))
            .map(|b| b.name.clone()),
    );
    reaches.sort();
    reaches.dedup();
    Said {
        id: r.id.clone(),
        answer: answer_en(&r.outcome, r.removable),
        holdings: r.holdings.iter().map(fact_en).collect(),
        way: if r.outcome == "review" { r.facts.iter().filter(|f| WAYS.contains(&f.code.as_str())).map(fact_en).collect() } else { vec![] },
        lost: r.loses.iter().map(fact_en).collect(),
        back: if r.comes_back.code.is_empty() { String::new() } else { fact_en(&r.comes_back) },
        gone: r.gone.iter().map(fact_en).collect(),
        reaches,
        frees: r.frees.clone(),
    }
}

impl Said {
    /// The resource's one line, after its id and name.
    pub fn line(&self) -> String {
        let mut out = self.answer.to_string();
        match self.answer {
            "can go" => {
                if !self.lost.is_empty() {
                    out += &format!("; loses {}", self.lost.join("; "));
                }
                if !self.back.is_empty() {
                    out += &format!("; comes back: {}", self.back);
                }
                if !self.gone.is_empty() {
                    out += &format!("; can't come back: {}", self.gone.join("; "));
                }
            }
            _ => {
                if !self.holdings.is_empty() {
                    out += &format!(": {}", self.holdings.join("; "));
                }
                if self.answer == "couldn't check" {
                    out += "; nothing was assumed";
                }
                if !self.way.is_empty() {
                    out += &format!("; your own way: {}", self.way.join("; "));
                }
            }
        }
        if !self.reaches.is_empty() {
            out += &format!("; goes with it: {}", self.reaches.join(", "));
        }
        out
    }
}

/// Every check the resource's action asked, each with its answer by the names every
/// interface uses: `nothing found`, `in use`, `of value`, `couldn't check`, `yours to decide`.
pub fn checks(r: &Resource) -> Vec<String> {
    r.evidence
        .iter()
        .map(|c| {
            let answer = if c.clear() {
                "nothing found"
            } else if c.found.is_empty() {
                "couldn't check"
            } else {
                match crate::outcome::type_name(&r.kind, &c.found[0].code) {
                    "use" => "in use",
                    "value" => "of value",
                    "unknown" => "couldn't check",
                    _ => "yours to decide",
                }
            };
            let said = crate::evidence::item_en(c);
            match said.strip_suffix(": nothing") {
                Some(what) if c.clear() => format!("{what}: {answer}"),
                _ => format!("{said} ({answer})"),
            }
        })
        .collect()
}

/// Every resource of the report, as every interface says it.
pub fn all(r: &ScanReport) -> Vec<Said> {
    r.worktrees.iter().chain(&r.items).chain(&r.processes).chain(&r.sessions).map(|x| of(x, r)).collect()
}

/// The scan as the MCP server returns it: totals, then each resource by id with its line,
/// disk and memory apart, then the notes.
pub fn summary(r: &ScanReport) -> String {
    let t = &r.totals;
    let mut out = vec![format!(
        "{} worktree(s), {} other item(s). Removable: {} ({}{}). Kept: {} ({}).",
        r.worktrees.len(),
        r.items.len(),
        t.removable_count,
        human(t.removable_bytes),
        crate::frees_en(Some(t.removable_bytes), t.removable_frees_bytes),
        t.blocked_count,
        human(t.blocked_bytes)
    )];
    let size = |x: &Resource| x.size_bytes.map(human).unwrap_or_else(|| "-".into());
    for w in &r.worktrees {
        let branch = w.wt().branch.as_deref().unwrap_or("detached");
        out.push(format!("{} {} {} [{branch}] {}", w.id, size(w), tilde(w.dir()), of(w, r).line()));
    }
    for i in &r.items {
        out.push(format!("{} {} {}: {} — {}", i.id, size(i), kind_en(&i.kind), i.name, of(i, r).line()));
    }
    if !r.processes.is_empty() || !r.sessions.is_empty() {
        out.push("Memory, not disk (`stop` takes these ids; a session is stopped only by a person):".into());
    }
    for i in r.processes.iter().chain(&r.sessions) {
        let mem = i.mem_bytes.map(human_mem).unwrap_or_else(|| "-".into());
        out.push(format!("{} {mem} {}: {} — {}", i.id, kind_en(&i.kind), i.name, of(i, r).line()));
    }
    if !r.kinds_off.is_empty() {
        out.push(format!("Kinds you turned off (checked, not listed): {}.", r.kinds_off.join(", ")));
    }
    // A module that didn't do its work, so the agent can say why less is offered.
    out.extend(crate::modules::broken_en(&r.modules).iter().map(|b| format!("module: {b}")));
    out.extend(r.notes.iter().map(|n| format!("note: {n}")));
    out.join("\n")
}
