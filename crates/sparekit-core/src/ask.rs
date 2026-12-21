//! Removing, stopping and restoring when the page asks.
//!
//! The page can only *ask*, by naming ids. Everything after that happens here: the core
//! checks the ids again, a dialog of the system shows what is left of them and what it
//! costs, and only the user's answer there removes anything. The page has no way to answer
//! it. Whoever runs the page (the desktop app, `sparekit serve`, the MCP server) says how
//! the question is put to the user.

use crate::util::{human, human_mem, tilde};
use crate::words::{self, ltr, Words};
use crate::{remove, remove_approved, stop, stop_approved, Config, Resource, ScanReport, State, Worktree};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// A request is being handled, dialog included. One at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Something is being removed right now.
static WORKING: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Take the one place there is for a request. False: another one is open.
pub fn begin() -> bool {
    !BUSY.swap(true, SeqCst)
}

pub fn end() {
    BUSY.store(false, SeqCst);
}

/// The program is closing: let the item being removed finish and be logged, and start no other.
pub fn finish() {
    QUITTING.store(true, SeqCst);
    while WORKING.load(SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verb {
    Remove,
    Stop,
    /// Bring back something sparekit removed.
    Restore,
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub verb: Verb,
    pub ids: Vec<String>,
    /// The language of the page the request came from.
    pub words: &'static Words,
    /// Who asked, for the log: "app" or "page".
    pub via: &'static str,
}

impl Request {
    /// `{"verb": "remove", "ids": ["1a2b3c4"], "lang": "he"}`. Anything that isn't exactly
    /// that is no request.
    pub fn parse(body: &str, via: &'static str) -> Option<Self> {
        let v: Value = serde_json::from_str(body).ok()?;
        let verb = match v.get("verb")?.as_str()? {
            "remove" => Verb::Remove,
            "stop" => Verb::Stop,
            "restore" => Verb::Restore,
            _ => return None,
        };
        let ids: Vec<String> = v.get("ids")?.as_array()?.iter().map(|i| i.as_str().map(String::from)).collect::<Option<_>>()?;
        let plain = |i: &String| !i.is_empty() && i.len() <= 64 && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        (!ids.is_empty() && ids.len() <= 1000 && ids.iter().all(plain))
            .then(|| Request { verb, ids, words: words::for_locale(v.get("lang").and_then(Value::as_str)), via })
    }
}

/// Thresholds the page wants to move.
#[derive(Debug, PartialEq)]
pub struct RulesRequest {
    pub rules: Vec<(String, u64)>,
    /// Kinds to turn on (true) or off (false).
    pub kinds: Vec<(String, bool)>,
    /// The language of the page the request came from.
    pub words: &'static Words,
    pub via: &'static str,
}

impl RulesRequest {
    /// `{"rules": {"recent_days": 14}, "kinds": {"ios-backup": false}, "lang": "he"}`.
    pub fn parse(body: &str, via: &'static str) -> Option<Self> {
        let v: Value = serde_json::from_str(body).ok()?;
        let rules: Vec<(String, u64)> = match v.get("rules") {
            Some(r) => r.as_object()?.iter().map(|(k, n)| Some((k.clone(), n.as_u64()?))).collect::<Option<_>>()?,
            None => vec![],
        };
        let kinds: Vec<(String, bool)> = match v.get("kinds") {
            Some(r) => r.as_object()?.iter().map(|(k, b)| Some((k.clone(), b.as_bool()?))).collect::<Option<_>>()?,
            None => vec![],
        };
        let n = rules.len() + kinds.len();
        (n > 0 && rules.len() <= 20 && kinds.len() <= 64)
            .then(|| RulesRequest { rules, kinds, words: words::for_locale(v.get("lang").and_then(Value::as_str)), via })
    }
}

/// Move the thresholds. A change that only keeps more is saved at once; one that would
/// offer more than now needs the user's yes, for all of it.
pub fn change_rules(
    cfg: &Config,
    req: &RulesRequest,
    ask: impl FnOnce(Question) -> bool,
    mut tell: impl FnMut(Value),
) -> Result<Value, String> {
    let w = req.words;
    let list = crate::settings::changes(&cfg.state_dir, &req.rules)?;
    let kinds = crate::settings::kind_changes(&cfg.state_dir, &req.kinds)?;
    if list.iter().any(|c| c.looser) || kinds.iter().any(|k| k.looser()) {
        tell(json!({"verb": "rules", "state": "asking"}));
        let row = |c: &crate::settings::Change| {
            let moved = w.app.from_to.replace("{a}", &c.from.to_string()).replace("{b}", &c.to.to_string()).replace("{unit}", &w.unit(&c.unit));
            let mut lines = vec![Line::new(moved)];
            if c.looser {
                lines.push(Line::new(if c.key == "hold_days" { w.app.rule_sooner.clone() } else { w.app.rule_looser.clone() }));
            }
            Row { name: w.rule(&c.key), size: None, lines }
        };
        let q = Question {
            title: w.app.ask_rules.to_string(),
            // What is asked about: more offered, or what is held deleted sooner.
            note: if !kinds.iter().any(|k| k.on) && list.iter().filter(|c| c.looser).all(|c| c.key == "hold_days") { w.app.rules_note_held.to_string() } else { w.app.rules_note.to_string() },
            groups: vec![Group {
                rows: list
                    .iter()
                    .map(row)
                    // Turning a kind on offers more; turning one off is shown with it, as it is
                    // saved with it.
                    .chain(kinds.iter().filter(|k| k.on).map(|k| Row { name: w.kind(&k.id), size: None, lines: vec![Line::new(w.app.kind_on.clone())] }))
                    .collect(),
                ..Default::default()
            }],
            danger: false,
            yes: &w.app.change,
            no: &w.app.cancel,
            rtl: w.rtl,
        };
        if !ask(q) {
            return Ok(json!({"verb": "rules", "state": "declined"}));
        }
    }
    if !list.is_empty() || !kinds.is_empty() {
        crate::settings::save_all(&cfg.state_dir, &list, &kinds, req.via)?;
    }
    let keys: Vec<&str> = list.iter().map(|c| c.key.as_str()).chain(kinds.iter().map(|k| k.id.as_str())).collect();
    Ok(json!({"verb": "rules", "state": "done", "done": keys}))
}

/// What the dialog says.
#[derive(Debug, PartialEq)]
pub struct Question {
    pub title: String,
    pub note: String,
    /// What each item holds and what it costs, by what happens to it.
    pub groups: Vec<Group>,
    /// Something goes or ends, as against coming back.
    pub danger: bool,
    pub yes: &'static str,
    pub no: &'static str,
    pub rtl: bool,
}

/// Things that go the same way. What is true of them all is said once, at the top.
#[derive(Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    pub lines: Vec<Line>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub size: Option<String>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// What the line is about, with its colon: "Quiet:". Empty for a sentence of its own.
    pub label: String,
    pub text: String,
    /// Something of the user's goes with it.
    pub loss: bool,
}

impl Line {
    fn new(text: String) -> Self {
        Line { text, ..Default::default() }
    }

    fn of(label: &str, text: String) -> Self {
        Line { label: label.into(), text, loss: false }
    }

    fn plain(&self) -> String {
        if self.label.is_empty() { self.text.clone() } else { format!("{} {}", self.label, self.text) }
    }
}

impl Group {
    fn new(title: &str, lines: Vec<Line>, rows: Vec<Row>) -> Self {
        let mut g = Group { title: title.into(), lines, rows };
        if g.rows.len() > 1 {
            let common: Vec<Line> =
                g.rows[0].lines.iter().filter(|l| g.rows.iter().all(|r| r.lines.contains(l))).cloned().collect();
            for r in &mut g.rows {
                r.lines.retain(|l| !common.contains(l));
            }
            g.lines.extend(common);
        }
        g
    }
}

impl Question {
    /// The whole question as text: its title, the note, then every part in order. What the
    /// terminal prints and an agent's client shows.
    pub fn text(&self) -> String {
        format!("{}\n{}\n\n{}", self.title, self.note, self.details())
    }

    /// All of it as plain text, for a dialog that has only that.
    pub fn details(&self) -> String {
        let mut out = Vec::new();
        for g in &self.groups {
            let mut top: Vec<String> = g.lines.iter().map(Line::plain).collect();
            if !g.title.is_empty() {
                top.insert(0, g.title.clone());
            }
            if !top.is_empty() {
                out.push(top.join("\n"));
            }
            for r in &g.rows {
                let mut t = r.name.clone();
                if let Some(s) = &r.size {
                    t += &format!(" · {s}");
                }
                for l in &r.lines {
                    t += &format!("\n{}", l.plain());
                }
                out.push(t);
            }
        }
        out.join("\n\n")
    }
}

/// Check again, ask, and do it one item at a time. `ask` is the user; `tell` is the page.
pub fn run(
    cfg: &Config,
    req: &Request,
    ask: impl FnOnce(Question) -> bool,
    mut tell: impl FnMut(Value),
) -> Result<Value, String> {
    let w = req.words;
    tell(json!({"state": "checking"}));
    if req.verb == Verb::Restore {
        return bring_back(cfg, req, w, ask, tell);
    }
    let (ok, mut kept) = check(cfg, req)?;
    if ok.is_empty() {
        return Ok(json!({"state": "done", "done": [], "kept": kept}));
    }
    let scan = State::new(&cfg.state_dir).scan_to_act_on()?;
    tell(json!({"state": "asking"}));
    let ids: Vec<String> = ok.iter().map(|o| o.0.clone()).collect();
    if !ask(question(w, req, &scan, &ids, &kept)) {
        return Ok(json!({"state": "declined"}));
    }

    WORKING.store(true, SeqCst);
    let mut done = Vec::new();
    let (mut freed, mut trashed) = (0i64, 0usize);
    for (n, (id, token)) in ok.iter().enumerate() {
        if QUITTING.load(SeqCst) {
            break;
        }
        tell(json!({"state": "working", "n": n + 1, "of": ok.len()}));
        // One call for each, so quitting waits for one item and not for all of them. Each
        // call checks its item once more, and removes it only if it is still what the
        // dialog described: a scan may have come in while the dialog was open.
        match act(cfg, req, id, token.as_deref()) {
            Ok(r) => {
                freed += r.freed;
                trashed += r.trashed as usize;
                done.push(id.clone());
            }
            Err(why) => kept.push(json!({"id": id, "why": why})),
        }
    }
    WORKING.store(false, SeqCst);
    Ok(json!({"state": "done", "done": done, "kept": kept, "freed": freed.max(0), "trashed": trashed}))
}

/// Restore what the page asked for: look again, ask, and bring each one back only if it is
/// still the removal the dialog described.
fn bring_back(
    cfg: &Config,
    req: &Request,
    w: &'static Words,
    ask: impl FnOnce(Question) -> bool,
    mut tell: impl FnMut(Value),
) -> Result<Value, String> {
    let waiting = crate::removed(cfg)?;
    let mut ok = Vec::new();
    let mut kept = Vec::new();
    let mut rows = Vec::new();
    for id in &req.ids {
        match waiting.iter().find(|r| &r.removal == id).or_else(|| waiting.iter().find(|r| &r.id == id)) {
            None => kept.push(json!({"id": id, "why": "nothing with this id is waiting to come back"})),
            Some(r) if !r.restorable => kept.push(json!({"id": id, "why": r.why_not.clone().unwrap_or_default()})),
            Some(r) => {
                let (name, place) = name_of(r.path.as_deref(), &r.name);
                let mut lines: Vec<Line> = place.map(|p| Line::of(&w.app.l_where, p)).into_iter().collect();
                lines.push(Line::of(&w.app.l_removed, ltr(r.time.get(..10).unwrap_or(&r.time))));
                lines.extend(r.branch.as_deref().map(|b| Line::of(&w.app.l_branch, ltr(b))));
                lines.extend(r.partly.as_ref().map(|p| Line { loss: true, ..Line::of(&w.app.l_part, p.to_string()) }));
                rows.push(Row { name, size: None, lines });
                ok.push((id.clone(), r.removal.clone()));
            }
        }
    }
    if ok.is_empty() {
        return Ok(json!({"state": "done", "verb": "restore", "done": [], "kept": kept}));
    }
    tell(json!({"state": "asking"}));
    let q = Question {
        title: w.ask_restore(ok.len()),
        // What comes back comes from where this machine puts what it removes.
        note: match crate::own_trash::bin(cfg) {
            Some((_, true)) => w.app.restore_note_held.to_string(),
            _ => w.app.restore_note.to_string(),
        },
        groups: vec![Group::new("", vec![], rows)],
        danger: false,
        yes: &w.app.restore,
        no: &w.app.cancel,
        rtl: w.rtl,
    };
    if !ask(q) {
        return Ok(json!({"state": "declined"}));
    }
    WORKING.store(true, SeqCst);
    let mut done = Vec::new();
    for (n, (id, removal)) in ok.iter().enumerate() {
        if QUITTING.load(SeqCst) {
            break;
        }
        tell(json!({"state": "working", "n": n + 1, "of": ok.len()}));
        // The same removal the dialog described, and only that one.
        let same = crate::removed(cfg)?.iter().any(|r| &r.removal == removal);
        let res = if same {
            crate::restore(cfg, std::slice::from_ref(removal), req.via).map(|mut v| v.remove(0))
        } else {
            Err("changed since you were asked about it: look at it again".to_string())
        };
        match res {
            Ok(r) if r.outcome.starts_with("restored") => done.push(id.clone()),
            Ok(r) => kept.push(json!({"id": id, "why": r.reason.unwrap_or(r.outcome)})),
            Err(why) => kept.push(json!({"id": id, "why": why})),
        }
    }
    WORKING.store(false, SeqCst);
    Ok(json!({"state": "done", "verb": "restore", "done": done, "kept": kept}))
}

/// The ids that can go now, and why the others can't.
type Approved = (String, Option<String>);
/// Id, whether it can go, why not, its token, and what keeps it.
type Checked = (String, bool, Option<String>, Option<String>, Vec<crate::model::Fact>);

fn check(cfg: &Config, req: &Request) -> Result<(Vec<Approved>, Vec<Value>), String> {
    let all: Vec<Checked> = match req.verb {
        Verb::Remove => remove(cfg, &req.ids, true, req.via)?
            .results
            .into_iter()
            .map(|r| (r.id, r.outcome == "would-remove", r.reason, r.token, r.because))
            .collect(),
        Verb::Stop => stop(cfg, &req.ids, true, req.via)?
            .into_iter()
            .map(|r| (r.id, r.outcome == "would-stop", r.reason, r.token, r.because))
            .collect(),
        Verb::Restore => vec![],
    };
    let (ok, kept): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.1);
    Ok((
        ok.into_iter().map(|r| (r.0, r.3)).collect(),
        kept.into_iter().map(|r| json!({"id": r.0, "why": r.2.unwrap_or_default(), "because": r.4})).collect(),
    ))
}

struct Done {
    freed: i64,
    trashed: bool,
}

fn act(cfg: &Config, req: &Request, id: &str, token: Option<&str>) -> Result<Done, String> {
    let verb = req.verb;
    // No token is no approval: a dry run always gives one.
    let token = token.ok_or("couldn't tie the answer to what was shown")?;
    let (outcome, reason, done) = match verb {
        Verb::Remove => {
            let r = remove_approved(cfg, &[(id.to_string(), token.to_string())], req.via)?.results.remove(0);
            let d = Done { freed: r.freed_bytes.unwrap_or(0), trashed: !r.trashed.is_empty() };
            (r.outcome, r.reason, d)
        }
        Verb::Stop => {
            let r = stop_approved(cfg, &[(id.to_string(), token.to_string())], req.via)?.remove(0);
            let ram = r.mem_bytes.unwrap_or(0) as i64;
            (r.outcome, r.reason, Done { freed: ram, trashed: false })
        }
        Verb::Restore => return Err("restore has its own path".into()),
    };
    if outcome == "removed" || outcome == "stopped" {
        Ok(done)
    } else {
        Err(reason.unwrap_or(outcome))
    }
}

fn question(w: &'static Words, req: &Request, scan: &ScanReport, ok: &[String], kept: &[Value]) -> Question {
    let stop = req.verb == Verb::Stop;
    let mut total = 0;
    let sessions: Vec<Resource> = scan.sessions.to_vec();
    // What can't be taken back comes first.
    let (mut now, mut wts, mut trash, mut ends) = (vec![], vec![], vec![], vec![]);
    let own_trash_days = ok
        .iter()
        .filter_map(|id| scan.items.iter().find(|i| &i.id == id))
        .find_map(|i| i.facts.iter().find(|f| f.code == "held_note").and_then(|f| f.args.get("days").cloned()));
    for id in ok {
        if let Some(t) = scan.worktrees.iter().find(|t| &t.id == id) {
            total += t.frees_bytes.or(t.size_bytes).unwrap_or(0);
            wts.push(worktree_row(w, t, &scan.items));
        } else if let Some(i) = scan.items.iter().chain(&scan.processes).chain(&sessions).find(|i| &i.id == id) {
            total += if stop { i.mem_bytes } else { i.frees_bytes.or(i.size_bytes) }.unwrap_or(0);
            match i.method.as_str() {
                "trash" => trash.push(item_row(w, i)),
                "terminate" | "simctl-shutdown" => ends.push(item_row(w, i)),
                _ => now.push(item_row(w, i)),
            }
        }
    }
    let groups = [
        Group::new(&w.app.g_now, vec![], now),
        Group::new(&w.app.g_worktrees, vec![], wts),
        match own_trash_days {
            // A machine with no trash: sparekit holds it, and says for how long.
            Some(days) => Group::new(&w.app.g_held, vec![Line::new(w.app.g_held_note.replace("{days}", &days))], trash),
            None => Group::new(&w.app.g_trash, vec![Line::new(w.app.g_trash_note.clone())], trash),
        },
        Group::new("", vec![Line::of(&w.app.l_closing, w.app.closing.clone())], ends),
        left_out(w, scan, kept),
    ];
    let size = if stop { human_mem(total) } else { human(total) };
    Question {
        title: w.ask(stop, ok.iter().all(|id| sessions.iter().any(|s| &s.id == id)), ok.len(), &size),
        note: w.checked(0),
        groups: groups.into_iter().filter(|g| !g.rows.is_empty()).collect(),
        danger: true,
        yes: if stop { &w.app.stop } else { &w.app.remove },
        no: &w.app.cancel,
        rtl: w.rtl,
    }
}

/// What was ticked and is left out since, each by name and why: the dialog's last part.
fn left_out(w: &Words, scan: &ScanReport, kept: &[Value]) -> Group {
    let all = scan.worktrees.iter().chain(&scan.items).chain(&scan.processes).chain(&scan.sessions);
    let rows: Vec<Row> = kept
        .iter()
        .map(|k| {
            let id = k["id"].as_str().unwrap_or_default();
            let name = all.clone().find(|r| r.id == id).map(|r| ltr(&r.name)).unwrap_or_else(|| id.to_string());
            let because: Vec<crate::model::Fact> = serde_json::from_value(k["because"].clone()).unwrap_or_default();
            let why = if because.is_empty() { k["why"].as_str().unwrap_or_default().to_string() } else { because.iter().map(|f| w.fact(f)).collect::<Vec<_>>().join("; ") };
            Row { name, size: None, lines: vec![Line::new(why)] }
        })
        .collect();
    Group { title: w.app.kept[(rows.len() > 1) as usize].replace("{n}", &rows.len().to_string()), lines: vec![], rows }
}

/// What a dialog asks, in whichever of its four forms, with what passed the dry run and
/// what was left out: every form shows `question`, and only `ok` may go on a yes.
pub struct Prepared {
    pub question: Question,
    pub ok: Vec<(String, String)>,
    pub kept: Vec<Value>,
}

/// Check the ids again (a dry run) and say what the dialog asks: the one question the app's
/// window, an alert of the system, the terminal and an agent's client all show.
pub fn prepare(cfg: &Config, verb: Verb, ids: &[String], via: &'static str, w: &'static Words) -> Result<Prepared, String> {
    let req = Request { verb, ids: ids.to_vec(), words: w, via };
    let (ok, kept) = check(cfg, &req)?;
    let scan = State::new(&cfg.state_dir).scan_to_act_on()?;
    let ids: Vec<String> = ok.iter().map(|o| o.0.clone()).collect();
    let question = question(w, &req, &scan, &ids, &kept);
    Ok(Prepared { question, ok: ok.into_iter().map(|(id, t)| (id, t.unwrap_or_default())).collect(), kept })
}

/// A path by its last part, with the whole of it under.
fn name_of(path: Option<&std::path::Path>, name: &str) -> (String, Option<String>) {
    match path {
        Some(p) => (ltr(&p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()), Some(ltr(&tilde(p)))),
        None => (name.into(), None),
    }
}

fn worktree_row(w: &Words, t: &Worktree, builds: &[Resource]) -> Row {
    let (name, place) = name_of(Some(t.dir()), "");
    let mut lines: Vec<Line> = place.into_iter().map(|p| Line::of(&w.app.l_where, p)).collect();
    if !t.wt().ignored_other.is_empty() {
        let mut list = ltr(&t.wt().ignored_other.iter().take(8).map(String::as_str).collect::<Vec<_>>().join(", "));
        let more = t.wt().ignored_other.len().saturating_sub(8);
        if more > 0 {
            list = format!("{list} {}", w.app.more.replace("{n}", &more.to_string()));
        }
        lines.push(Line::of(&w.app.l_copied, w.app.copied_first.replace("{list}", &list)));
    }
    let stays = match &t.wt().branch {
        Some(b) => w.app.branch_stays.replace("{branch}", &ltr(b)),
        None => w.app.commits_stay.clone(),
    };
    lines.push(Line::of(&w.app.l_stays, stays));
    lines.push(Line::of(&w.app.l_rebuild, w.app.rebuild.clone()));
    lines.extend(gone(w, "worktree"));
    // The build folders that go with it, by name and size.
    let mut with: Vec<String> = t.wt().parts.iter().filter(|p| p.name != "other files").map(|p| format!("{} {}", p.name, human(p.bytes))).collect();
    with.extend(
        builds
            .iter()
            .filter(|b| b.in_worktree.as_deref() == Some(t.id.as_str()) || t.reach.as_ref().is_some_and(|r| r.inside.contains(&b.id)))
            .filter(|b| !t.wt().parts.iter().any(|p| p.name == b.name))
            .map(|b| format!("{} {}", b.name, b.size_bytes.map(human).unwrap_or_default()).trim().to_string()),
    );
    if !with.is_empty() {
        lines.push(Line::of(&w.app.l_with, ltr(&with.join(", "))));
    }
    Row { name, size: Some(ltr(&t.size_bytes.map(human).unwrap_or("?".into()))), lines }
}

/// Nothing of the user's is in these: a build's output, a download, or what only memory
/// holds. The same list as the page's NOTHING_LOST.
const NOTHING_LOST: &[&str] = &[
    "downloaded_only", "model_setup", "build_output", "derived_data", "cache_downloads", "proc_state", "proc_device_state",
    "session_loses", "device_empty",
];

fn item_row(w: &Words, i: &Resource) -> Row {
    let size = i.mem_bytes.map(human_mem).or(i.size_bytes.map(human)).unwrap_or("?".into());
    let mut lines = vec![];
    if let Some(p) = i.path.as_deref().map(tilde).filter(|p| *p != i.name) {
        lines.push(Line::of(&w.app.l_where, ltr(&p)));
    }
    let session = i.kind == "proc-session";
    if session {
        lines.extend(i.facts.iter().map(|f| {
            let arg = |k: &str| f.args.get(k).cloned().unwrap_or_default();
            match f.code.as_str() {
                "session_quiet" => Line::of(&w.app.l_quiet, format!("{} {}", arg("hours"), w.unit("hours"))),
                "session_quiet_days" => Line::of(&w.app.l_quiet, format!("{} {}", arg("days"), w.unit("days"))),
                "proc_cwd" => Line::of(&w.app.l_where, ltr(&arg("path"))),
                _ => Line::new(w.fact(f)),
            }
        }));
    }
    for l in &i.loses {
        let loss = !NOTHING_LOST.contains(&l.code.as_str());
        let (goes, stays) = match w.app.halves.get(&l.code) {
            Some([goes, stays]) => (goes.clone(), Some(stays.clone())),
            None => (w.fact(l), None),
        };
        lines.push(Line { loss, ..Line::of(&w.app.l_lost, goes) });
        lines.extend(stays.map(|s| Line::of(&w.app.l_stays, s)));
    }
    if i.method != "trash" && !i.comes_back.code.is_empty() {
        let label = if session { &w.app.l_resume } else { &w.app.l_back };
        lines.push(Line::of(label, w.fact(&i.comes_back)));
    }
    lines.extend(gone(w, &i.kind));
    // Every process the stop ends, by program, as the approval names them.
    if let Some(r) = i.reach.as_ref().filter(|r| !r.processes.is_empty()) {
        let mut seen: Vec<(String, usize)> = vec![];
        for p in &r.processes {
            match seen.iter_mut().find(|(n, _)| *n == p.name) {
                Some((_, k)) => *k += 1,
                None => seen.push((p.name.clone(), 1)),
            }
        }
        let list = seen.iter().map(|(n, k)| if *k > 1 { format!("{n} ×{k}") } else { n.clone() }).collect::<Vec<_>>().join(", ");
        lines.push(Line::of(&w.app.l_ends, ltr(&list)));
    }
    Row { name: i.name.clone(), size: Some(ltr(&size)), lines }
}

/// What can't come back and is nothing of the user's: the same list as the page's.
const GONE_NOT_MINE: &[&str] = &["gone_nothing", "gone_logs", "gone_temp", "gone_settings"];

/// What can't come back, as its kind declares it: said in every form of the dialog.
fn gone(w: &Words, kind: &str) -> Vec<Line> {
    let k = crate::provider::kind(kind);
    k.map(|k| k.gone.iter().map(|c| Line { loss: !GONE_NOT_MINE.contains(c), ..Line::of(&w.app.l_gone, w.fact(&crate::model::Fact::new(c, &[]))) }).collect())
        .unwrap_or_default()
}

/// Can this process put a question on the user's screen? Not over SSH, and not where the
/// system has no screen or nothing to ask with.
pub fn can_ask_system() -> bool {
    crate::platform::has_alert(any_screen()) && std::env::var_os("SSH_CONNECTION").is_none() && std::env::var_os("SSH_TTY").is_none()
}

/// Whether a dialog may be shown on a screen where another program could answer it (X11):
/// the settings say, and a file that can't be read says no.
fn any_screen() -> bool {
    let cfg = Config::from_env();
    cfg.dialog_on_x11 && cfg.settings_error.is_none()
}

/// Ask a plain question in the system's dialog. None when nothing here can ask; true only
/// when the person pressed `yes`.
pub fn system_question(title: &str, text: &str, no: &str, yes: &str) -> Option<bool> {
    can_ask_system().then(|| crate::platform::alert(any_screen(), title, text, no, yes))
}

/// How much of the list one alert holds: it doesn't scroll.
const ALERT_ITEMS: usize = 10;

/// Ask in an alert of the system, for a page that runs outside the desktop app. True only
/// when the user pressed the button that removes: Return and Escape cancel, and so does an
/// alert nobody answered in ten minutes, or one that couldn't be shown.
pub fn system_dialog(q: &Question) -> bool {
    if !can_ask_system() {
        return false;
    }
    let details = q.details();
    let all: Vec<&str> = details.split("\n\n").collect();
    let mut text = format!("{}\n\n{}", q.note, all.iter().take(ALERT_ITEMS).copied().collect::<Vec<_>>().join("\n\n"));
    if all.len() > ALERT_ITEMS {
        text.push_str(&format!("\n\n+ {}", all.len() - ALERT_ITEMS));
    }
    crate::platform::alert(any_screen(), &q.title, &text, q.no, q.yes)
}

// Unix only until stage 9.5 opens worktrees on Windows: every scene removes or restores one.
#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            // No maintenance left running in the folder after a commit (git 2.47 starts it in
            // the background): it is a git working there, and a scan rightly sees it.
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "maintenance.auto")
            .env("GIT_CONFIG_VALUE_0", "false")
            .env("GIT_CONFIG_KEY_1", "gc.auto")
            .env("GIT_CONFIG_VALUE_1", "0")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// A throwaway repo with two clean worktrees, scanned.
    pub(crate) struct Fx {
        _tmp: tempfile::TempDir,
        pub cfg: Config,
        pub a: PathBuf,
        pub b: PathBuf,
        pub ids: Vec<String>,
    }

    pub(crate) fn fx() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let repo = base.join("src/demo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("f"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "one"]);
        let (a, b) = (base.join("src/wt-a"), base.join("src/wt-b"));
        for (p, n) in [(&a, "a"), (&b, "b")] {
            git(&repo, &["worktree", "add", "-q", "-b", n, p.to_str().unwrap()]);
        }
        let cfg = Config::isolated(base.join("state"));
        let r = crate::scan(&cfg, &[base.join("src")]).unwrap();
        let id = |p: &PathBuf| r.worktrees.iter().find(|w| w.dir() == p && w.removable).expect("removable").id.clone();
        let ids = vec![id(&a), id(&b)];
        Fx { _tmp: tmp, cfg, a, b, ids }
    }

    fn req(ids: &[String]) -> Request {
        Request { verb: Verb::Remove, ids: ids.to_vec(), words: words::for_locale(Some("he")), via: "app" }
    }

    /// What is gone for good comes first, what all of a group share is said once, and a loss of
    /// the user's own is marked.
    #[test]
    fn the_question_is_grouped_by_what_happens() {
        let item = |id: &str, method: &str, loses: &str| Resource {
            id: id.into(),
            name: format!("thing {id}"),
            method: *crate::model::Method::ALL.iter().find(|m| **m == method).expect("a method"),
            size_bytes: Some(1 << 30),
            loses: vec![crate::Fact::new(loses, &[])],
            comes_back: crate::Fact::new("cb_device", &[]),
            ..Default::default()
        };
        let items = vec![item("a", "trash", "derived_data"), item("b", "trash", "derived_data"), item("c", "simctl-delete", "device_data")];
        let scan = ScanReport { items, ..Default::default() };
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let w = words::for_locale(None);
        let q = question(w, &req(&ids), &scan, &ids, &[]);
        assert_eq!(q.groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), [w.app.g_now.as_str(), w.app.g_trash.as_str()]);
        assert!(q.groups[0].rows[0].lines[0].loss && q.danger);
        assert_eq!(q.groups[1].lines.len(), 2, "{:?}", q.groups[1]);
        assert!(q.groups[1].rows.iter().all(|r| r.lines.is_empty()));
        let text = q.details();
        assert!(ids.iter().all(|i| text.contains(&format!("thing {i}"))) && text.matches("Lost:").count() == 2, "{text}");
    }

    #[test]
    fn the_dialog_names_every_process_the_stop_ends() {
        let s = crate::AgentSession {
            id: "5e55".into(),
            kind: "proc-session".into(),
            name: "Parser work".into(),
            mem_bytes: Some(600 << 20),
            removable: true,
            facts: vec![
                crate::model::Fact::new("session_quiet_days", &[("days", "5".into())]),
                crate::model::Fact::new("proc_cwd", &[("path", "/w/atlas".into())]),
            ],
            loses: vec![crate::model::Fact::new("session_loses", &[])],
            comes_back: crate::model::Fact::new("cb_session", &[]),
            method: crate::model::Method::Terminate,
            reach: Some(crate::model::Reach {
                processes: [("claude", "session"), ("some-mcp", "own"), ("node", "own"), ("node", "own")]
                    .iter()
                    .enumerate()
                    .map(|(n, (name, role))| crate::model::Reached { pid: n as i32 + 10, start: "s".into(), role: (*role).into(), name: (*name).into() })
                    .collect(),
                inside: vec![],
            }),
            session: Some(crate::model::SessionParts {
                agent: "Claude Code".into(),
                cwd: Some("/w/atlas".into()),
                quiet_secs: Some(5 * 86_400),
                ..Default::default()
            }),
            ..Default::default()
        };
        let scan = ScanReport { sessions: vec![s], ..Default::default() };
        let req = Request { verb: Verb::Stop, ids: vec!["5e55".into()], words: words::for_locale(Some("he")), via: "app" };
        let q = question(req.words, &req, &scan, &req.ids, &[]);
        assert!(q.title.contains("סשן אחד"), "{}", q.title);
        for part in ["Parser work", "/w/atlas", "שקט", "5", "נשאר: השיחה והקבצים", "כדי להמשיך:"] {
            assert!(q.details().contains(part), "{part}: {}", q.details());
        }
        assert!(!q.details().contains('{'), "{}", q.details());
        let en = question(words::for_locale(None), &req, &scan, &req.ids, &[]);
        assert!(en.title.starts_with("Stop 1 session") && en.details().contains("Quiet: 5 days"), "{en:?}");
        // The dialog names every process the stop ends.
        assert!(en.details().contains("Ends: ") && en.details().contains("claude, some-mcp, node ×2"), "{}", en.details());
        assert!(q.details().contains("מסיים:"), "{}", q.details());
    }

    #[test]
    fn only_the_exact_request_is_one() {
        let p = |s: &str| Request::parse(s, "page");
        let r = p(r#"{"verb":"remove","ids":["1a2b3c4","5d6e7f8"],"lang":"he"}"#).unwrap();
        assert_eq!((r.verb, r.ids.len(), r.words.rtl, r.via), (Verb::Remove, 2, true, "page"));
        assert_eq!(p(r#"{"verb":"stop","ids":["1a2b3c4"]}"#).unwrap().verb, Verb::Stop);
        for bad in [
            "", "{}", r#"{"verb":"remove"}"#, r#"{"verb":"remove","ids":[]}"#, r#"{"verb":"remove","ids":["a",""]}"#,
            r#"{"verb":"remove","ids":["../x"]}"#, r#"{"verb":"remove","ids":["/etc"]}"#, r#"{"verb":"remove","ids":[7]}"#,
            r#"{"verb":"undo","ids":["a"]}"#, r#"{"verb":"remove","ids":"a"}"#,
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_rule_gets_looser_only_on_a_yes_and_stricter_without_a_question() {
        let t = tempfile::tempdir().unwrap();
        let cfg = Config::isolated(t.path().to_path_buf());
        let value = |k: &str| crate::settings::now(t.path()).unwrap().into_iter().find(|r| r.key == k).unwrap().value;
        let want = |body: &str| RulesRequest::parse(body, "page").unwrap();
        let strict = want(r#"{"rules":{"recent_days":14}}"#);
        assert_eq!(change_rules(&cfg, &strict, |_| panic!("asked"), |_| {}).unwrap()["done"], json!(["recent_days"]));
        assert_eq!(value("recent_days"), 14);
        // One of the two offers more: both wait for the answer.
        let mixed = want(r#"{"rules":{"recent_days":3,"model_idle_days":90},"lang":"he"}"#);
        let mut asked = None;
        assert_eq!(change_rules(&cfg, &mixed, |q| { asked = Some(q); false }, |_| {}).unwrap()["state"], "declined");
        assert!(asked.unwrap().details().contains('3'));
        assert_eq!((value("recent_days"), value("model_idle_days")), (14, 30));
        change_rules(&cfg, &mixed, |_| true, |_| {}).unwrap();
        assert_eq!((value("recent_days"), value("model_idle_days")), (3, 90));
        for bad in ["{}", r#"{"rules":{}}"#, r#"{"rules":{"recent_days":-1}}"#, r#"{"rules":{"recent_days":"3"}}"#, r#"{"rules":["recent_days"]}"#] {
            assert_eq!(RulesRequest::parse(bad, "page"), None, "{bad}");
        }
        // Every rule and its unit have their words in every language.
        for r in crate::settings::now(t.path()).unwrap() {
            for w in words::all() {
                assert_ne!(w.rule(&r.key), r.key, "{}", w.lang);
                assert!(w.page.contains_key(&format!("y_unit_{}", r.unit)), "{} {}", w.lang, r.unit);
            }
        }
    }

    fn kinds_req(body: &str) -> RulesRequest {
        RulesRequest::parse(body, "page").unwrap()
    }

    fn kind_log(dir: &std::path::Path) -> String {
        std::fs::read_to_string(dir.join("log.jsonl")).unwrap_or_default()
    }

    #[test]
    fn turning_a_kind_off_is_saved_at_once_and_logged_first() {
        let t = tempfile::tempdir().unwrap();
        let cfg = Config::isolated(t.path().to_path_buf());
        let done = change_rules(&cfg, &kinds_req(r#"{"kinds":{"ios-backup":false}}"#), |_| panic!("asked"), |_| {}).unwrap();
        assert_eq!(done["state"], "done");
        assert_eq!(crate::settings::kinds_off(t.path()).unwrap(), ["ios-backup"]);
        assert!(kind_log(t.path()).contains(r#""kind":"ios-backup","on":false"#), "{}", kind_log(t.path()));
        // An id no kind has is refused, and saves nothing; a value that isn't yes or no isn't a request.
        assert!(change_rules(&cfg, &kinds_req(r#"{"kinds":{"no-such-kind":false}}"#), |_| true, |_| {}).is_err());
        assert_eq!(RulesRequest::parse(r#"{"kinds":{"ios-backup":"off"}}"#, "page"), None);
    }

    #[test]
    fn turning_a_kind_on_needs_a_yes_and_is_logged_first() {
        let t = tempfile::tempdir().unwrap();
        let cfg = Config::isolated(t.path().to_path_buf());
        change_rules(&cfg, &kinds_req(r#"{"kinds":{"ios-backup":false}}"#), |_| panic!("asked"), |_| {}).unwrap();
        let on = kinds_req(r#"{"kinds":{"ios-backup":true},"lang":"he"}"#);
        let mut asked = None;
        assert_eq!(change_rules(&cfg, &on, |q| { asked = Some(q); false }, |_| {}).unwrap()["state"], "declined");
        assert!(asked.unwrap().details().contains(&words::for_locale(Some("he")).kind("ios-backup")));
        assert_eq!(crate::settings::kinds_off(t.path()).unwrap(), ["ios-backup"], "a no changes nothing");
        assert!(!kind_log(t.path()).contains(r#""on":true"#));
        change_rules(&cfg, &on, |_| true, |_| {}).unwrap();
        assert!(crate::settings::kinds_off(t.path()).unwrap().is_empty());
        assert!(kind_log(t.path()).contains(r#""kind":"ios-backup","on":true"#), "{}", kind_log(t.path()));
    }

    #[test]
    fn no_means_nothing_is_removed() {
        let f = fx();
        let end = run(&f.cfg, &req(&f.ids), |_| false, |_| {}).unwrap();
        assert_eq!(end["state"], "declined");
        assert!(f.a.exists() && f.b.exists());
    }

    #[test]
    fn yes_removes_what_was_asked_about_and_logs_it() {
        let f = fx();
        // `b` gets work after the scan: it isn't among what goes, and is named last as left
        // out, with why.
        std::fs::write(f.b.join("new"), "work").unwrap();
        let mut asked = None;
        let end = run(&f.cfg, &req(&f.ids), |q| { asked = Some(q); true }, |_| {}).unwrap();
        let q = asked.unwrap();
        let (goes, left) = q.groups.split_at(q.groups.len() - 1);
        assert!(goes.iter().flat_map(|g| &g.rows).any(|r| r.name.contains("wt-a")), "{q:?}");
        assert!(!goes.iter().flat_map(|g| &g.rows).any(|r| r.name.contains("wt-b")), "{q:?}");
        assert!(left[0].rows[0].name.contains("wt-b") && !left[0].rows[0].lines[0].text.is_empty(), "{q:?}");
        assert_eq!(end["done"], json!([f.ids[0]]));
        assert_eq!(end["kept"][0]["id"], json!(f.ids[1]));
        assert!(!f.a.exists() && f.b.join("new").exists());
        let log = std::fs::read_to_string(f.cfg.state_dir.join("log.jsonl")).unwrap();
        assert!(log.contains("\"via\":\"app\"") && log.contains("\"removed\""), "{log}");
    }

    #[test]
    fn what_was_removed_comes_back_only_on_a_yes() {
        let f = fx();
        let only = req(&f.ids[..1]);
        run(&f.cfg, &only, |_| true, |_| {}).unwrap();
        assert!(!f.a.exists());
        let back = Request { verb: Verb::Restore, ids: f.ids[..1].to_vec(), words: words::for_locale(None), via: "app" };
        let end = run(&f.cfg, &back, |_| false, |_| {}).unwrap();
        assert_eq!(end["state"], "declined");
        assert!(!f.a.exists());
        let mut asked = None;
        let end = run(&f.cfg, &back, |q| { asked = Some(q); true }, |_| {}).unwrap();
        assert!(asked.unwrap().details().contains("wt-a"));
        assert_eq!((end["verb"].as_str(), &end["done"]), (Some("restore"), &json!([f.ids[0]])));
        assert!(f.a.join(".git").exists());
        // Nothing waits any more: a second request has nothing to ask about.
        let end = run(&f.cfg, &back, |_| panic!("no question"), |_| {}).unwrap();
        assert_eq!(end["done"], json!([]));
        assert!(end["kept"][0]["why"].as_str().unwrap().contains("waiting"));
    }

    #[test]
    fn work_started_while_the_dialog_is_open_is_kept() {
        let f = fx();
        let a = f.a.clone();
        let end = run(&f.cfg, &req(&f.ids[..1]), |_| { std::fs::write(a.join("new"), "work").unwrap(); true }, |_| {}).unwrap();
        assert_eq!(end["done"], json!([]));
        assert!(f.a.join("new").exists());
    }

    #[test]
    fn nothing_left_means_no_question() {
        let f = fx();
        std::fs::write(f.a.join("new"), "work").unwrap();
        let end = run(&f.cfg, &req(&f.ids[..1]), |_| panic!("asked"), |_| {}).unwrap();
        assert_eq!(end["kept"].as_array().unwrap().len(), 1);
    }
}
