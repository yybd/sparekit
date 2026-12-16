//! Removing and stopping from the window.
//!
//! The page can only *ask*: it navigates to `sparekit:remove?ids=…`, which this app catches
//! and never loads. Everything after that happens here: the core checks the ids again, a
//! native dialog shows what is left of them and what it costs, and only the user's answer
//! there removes anything. The page has no way to answer it, and the HTTP server still has
//! no route that removes.

use crate::words::{self, Words};
use serde_json::{json, Value};
use sparekit_core::util::{human, human_mem, tilde};
use sparekit_core::{fact_en, remove, remove_approved, stop, stop_approved, Config, Item, ScanReport, State, Worktree};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use tauri::{AppHandle, Manager, Url};

pub const SCHEME: &str = "sparekit";

/// A request is being handled, dialog included. One at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Something is being removed right now.
static WORKING: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);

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
    pub hebrew: bool,
}

/// `sparekit:remove?ids=1a2b3c4,5d6e7f8&lang=he`. Anything that isn't exactly that is no request.
pub fn parse(url: &Url) -> Option<Request> {
    let verb = match (url.scheme(), url.path()) {
        (SCHEME, "remove") => Verb::Remove,
        (SCHEME, "stop") => Verb::Stop,
        (SCHEME, "restore") => Verb::Restore,
        _ => return None,
    };
    let get = |k: &str| url.query_pairs().find(|(q, _)| q == k).map(|(_, v)| v.into_owned());
    let ids: Vec<String> = get("ids")?.split(',').map(str::to_string).collect();
    let plain = |s: &String| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (ids.len() <= 1000 && ids.iter().all(plain))
        .then(|| Request { verb, ids, hebrew: get("lang").as_deref() == Some("he") })
}

/// What the dialog says.
#[derive(Debug, PartialEq)]
pub struct Question {
    pub title: String,
    pub note: String,
    /// What each item holds and what it costs; long, so it scrolls.
    pub details: String,
    pub yes: &'static str,
    pub no: &'static str,
    pub rtl: bool,
}

/// Check again, ask, and do it one item at a time. `ask` is the user; `tell` is the page.
pub fn run(
    cfg: &Config,
    req: &Request,
    ask: impl FnOnce(Question) -> bool,
    mut tell: impl FnMut(Value),
) -> Result<Value, String> {
    let w = words::in_hebrew(req.hebrew);
    tell(json!({"state": "checking"}));
    if req.verb == Verb::Restore {
        return bring_back(cfg, req, w, ask, tell);
    }
    let (ok, mut kept) = check(cfg, req)?;
    if ok.is_empty() {
        return Ok(json!({"state": "done", "done": [], "kept": kept}));
    }
    let scan = State::new(&cfg.state_dir).load_scan()?;
    tell(json!({"state": "asking"}));
    let ids: Vec<String> = ok.iter().map(|o| o.0.clone()).collect();
    if !ask(question(w, req, &scan, &ids, kept.len())) {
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
        match act(cfg, req.verb, id, token.as_deref()) {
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
/// still the removal the dialog described (its time in the log is the token).
fn bring_back(
    cfg: &Config,
    req: &Request,
    w: &'static Words,
    ask: impl FnOnce(Question) -> bool,
    mut tell: impl FnMut(Value),
) -> Result<Value, String> {
    let waiting = sparekit_core::removed(cfg)?;
    let mut ok = Vec::new();
    let mut kept = Vec::new();
    let mut details = Vec::new();
    for id in &req.ids {
        match waiting.iter().find(|r| &r.id == id) {
            None => kept.push(json!({"id": id, "why": "nothing with this id is waiting to come back"})),
            Some(r) if !r.restorable => kept.push(json!({"id": id, "why": r.why_not.clone().unwrap_or_default()})),
            Some(r) => {
                let mut d = format!("{}\n{} {}", r.path.as_deref().map(tilde).map(|p| ltr(&p)).unwrap_or(r.name.clone()), w.removed_on, ltr(&r.time));
                if let Some(b) = &r.branch {
                    d.push_str(&format!(", {} {}", w.branch, ltr(b)));
                }
                if let Some(p) = &r.partly {
                    d.push_str(&format!("\n{} {p}", w.in_part));
                }
                details.push(d);
                ok.push((id.clone(), r.time.clone()));
            }
        }
    }
    if ok.is_empty() {
        return Ok(json!({"state": "done", "verb": "restore", "done": [], "kept": kept}));
    }
    tell(json!({"state": "asking"}));
    let q = Question {
        title: w.ask_restore(ok.len()),
        note: w.restore_note.to_string(),
        details: details.join("\n\n"),
        yes: w.restore,
        no: w.cancel,
        rtl: req.hebrew,
    };
    if !ask(q) {
        return Ok(json!({"state": "declined"}));
    }
    WORKING.store(true, SeqCst);
    let mut done = Vec::new();
    for (n, (id, time)) in ok.iter().enumerate() {
        if QUITTING.load(SeqCst) {
            break;
        }
        tell(json!({"state": "working", "n": n + 1, "of": ok.len()}));
        let same = sparekit_core::removed(cfg)?.iter().find(|r| &r.id == id).is_some_and(|r| &r.time == time);
        let res = if same {
            sparekit_core::restore(cfg, std::slice::from_ref(id), "app").map(|mut v| v.remove(0))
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

fn check(cfg: &Config, req: &Request) -> Result<(Vec<Approved>, Vec<Value>), String> {
    let all: Vec<(String, bool, Option<String>, Option<String>)> = match req.verb {
        Verb::Remove => remove(cfg, &req.ids, true, "app")?
            .results
            .into_iter()
            .map(|r| (r.id, r.outcome == "would-remove", r.reason, r.token))
            .collect(),
        Verb::Stop => stop(cfg, &req.ids, true, "app")?
            .into_iter()
            .map(|r| (r.id, r.outcome == "would-stop", r.reason, r.token))
            .collect(),
        Verb::Restore => vec![],
    };
    let (ok, kept): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.1);
    Ok((
        ok.into_iter().map(|r| (r.0, r.3)).collect(),
        kept.into_iter().map(|r| json!({"id": r.0, "why": r.2.unwrap_or_default()})).collect(),
    ))
}

struct Done {
    freed: i64,
    trashed: bool,
}

fn act(cfg: &Config, verb: Verb, id: &str, token: Option<&str>) -> Result<Done, String> {
    // No token is no approval: a dry run always gives one.
    let token = token.ok_or("couldn't tie the answer to what was shown")?;
    let (outcome, reason, done) = match verb {
        Verb::Remove => {
            let r = remove_approved(cfg, &[(id.to_string(), token.to_string())], "app")?.results.remove(0);
            let d = Done { freed: r.freed_bytes.unwrap_or(0), trashed: !r.trashed.is_empty() };
            (r.outcome, r.reason, d)
        }
        Verb::Stop => {
            let r = stop_approved(cfg, &[(id.to_string(), token.to_string())], "app")?.remove(0);
            (r.outcome, r.reason, Done { freed: 0, trashed: false })
        }
        Verb::Restore => return Err("restore has its own path".into()),
    };
    if outcome == "removed" || outcome == "stopped" {
        Ok(done)
    } else {
        Err(reason.unwrap_or(outcome))
    }
}

fn question(w: &'static Words, req: &Request, scan: &ScanReport, ok: &[String], kept: usize) -> Question {
    let stop = req.verb == Verb::Stop;
    let mut total = 0;
    let mut trash = false;
    let mut details = Vec::new();
    for id in ok {
        if let Some(t) = scan.worktrees.iter().find(|t| &t.id == id) {
            total += t.frees_bytes.or(t.size_bytes).unwrap_or(0);
            details.push(if req.hebrew {
                worktree_he(t)
            } else {
                format!("{}\n{}", tilde(&t.path), scan.summary_id(id).unwrap_or_default())
            });
        } else if let Some(i) = scan.items.iter().chain(&scan.processes).find(|i| &i.id == id) {
            total += if stop { i.mem_bytes } else { i.frees_bytes.or(i.size_bytes) }.unwrap_or(0);
            trash |= i.method == "trash";
            details.push(if req.hebrew { item_he(i) } else { scan.summary_id(id).unwrap_or_default() });
        }
    }
    let size = if stop { human_mem(total) } else { human(total) };
    Question {
        title: w.ask(stop, ok.len(), &size),
        note: w.checked(trash, kept),
        details: details.join("\n\n"),
        yes: if stop { w.stop } else { w.remove },
        no: w.cancel,
        rtl: req.hebrew,
    }
}

/// Kept left to right inside a Hebrew line.
fn ltr(s: &str) -> String {
    format!("\u{2066}{s}\u{2069}")
}

fn worktree_he(t: &Worktree) -> String {
    let mut out = vec![format!("{} · {}", ltr(&tilde(&t.path)), ltr(&t.size_bytes.map(human).unwrap_or("?".into())))];
    if !t.ignored_other.is_empty() {
        let list = t.ignored_other.iter().take(8).map(String::as_str).collect::<Vec<_>>().join(", ");
        let more = t.ignored_other.len().saturating_sub(8);
        let more = if more > 0 { format!(" ועוד {more}") } else { String::new() };
        out.push(format!("מועתקים קודם, וחוזרים בשחזור: {}{more}", ltr(&list)));
    }
    out.push(match &t.branch {
        Some(b) => format!("הענף {} נשאר עם כל ה-commits. תיקיות בנייה צריך לבנות מחדש.", ltr(b)),
        None => "כל ה-commits נשארים. תיקיות בנייה צריך לבנות מחדש.".into(),
    });
    out.join("\n")
}

fn item_he(i: &Item) -> String {
    let size = i.mem_bytes.map(human_mem).or(i.size_bytes.map(human)).unwrap_or("?".into());
    let place = i.path.as_deref().map(tilde).unwrap_or_default();
    let mut out = vec![format!("{} · {}", ltr(&i.name), ltr(&size))];
    if !place.is_empty() && place != i.name {
        out.push(ltr(&place));
    }
    for l in &i.loses {
        let a = |k: &str| ltr(l.args.get(k).map(String::as_str).unwrap_or("?"));
        out.push(match l.code.as_str() {
            "downloaded_only" => "רק קבצים שהורדו, שום דבר שלך".into(),
            "build_output" => format!("רק תוצר בנייה ({}), הקבצים שלך נשארים", a("name")),
            "derived_data" => "תוצרי הבנייה, הלוגים והאינדקס של Xcode".into(),
            "device_apps" => format!("יימחקו {} אפליקציות וכל מה שהן שמרו: {}", a("n"), a("apps")),
            "device_empty" => "הגדרות הסימולטור. אין בו אפליקציות".into(),
            "avd_data" => "הנתונים של האמולטור: אפליקציות, מה שהן שמרו וה-snapshots".into(),
            "runtime_devices" => format!("{} סימולטורים יפסיקו לעבוד עד שיחזור: {}", a("n"), a("names")),
            "proc_state" => "מה שהוא מחזיק בזיכרון. הקבצים בדיסק נשארים".into(),
            "proc_device_state" => "מה שהאפליקציות הפתוחות בו לא שמרו".into(),
            _ => ltr(&fact_en(l)), // A new kind: in English rather than not at all.
        });
    }
    out.push(
        match i.method.as_str() {
            "trash" => "עובר לפח, ואפשר לשחזר עד שמרוקנים אותו".into(),
            "simctl-delete" => "נמחק מייד ולא חוזר. אפשר ליצור סימולטור חדש, בלי הנתונים של זה".into(),
            "terminate" | "simctl-shutdown" => "מתבקש להיסגר, לא בכוח".into(),
            _ => format!("נמחק מייד. כדי להחזיר: {}", ltr(&fact_en(&i.comes_back))),
        },
    );
    out.join("\n")
}

/// Handle a request from the page in the background. A second one while the first is open
/// is ignored.
pub fn start(app: &AppHandle, req: Request) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let cfg = Config::from_env();
        let end = run(&cfg, &req, |q| ask(&app, q), |v| tell(&app, &v)).unwrap_or_else(|e| json!({"state": "error", "why": e}));
        let changed = end["done"].as_array().is_some_and(|d| !d.is_empty());
        BUSY.store(false, SeqCst);
        tell(&app, &end);
        if changed {
            app.state::<sparekit_core::web::Page>().rescan();
        }
    });
}

/// The app is closing: let the item being removed finish and be logged, and start no other.
pub fn finish() {
    QUITTING.store(true, SeqCst);
    while WORKING.load(SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn tell(app: &AppHandle, v: &Value) {
    if let Some(win) = app.get_webview_window(crate::WINDOW) {
        let _ = win.eval(format!("window.sparekitSays && sparekitSays({v})"));
    }
}

fn ask(app: &AppHandle, q: Question) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let shown = app.run_on_main_thread(move || {
        let _ = tx.send(dialog(&q));
    });
    shown.is_ok() && rx.recv().unwrap_or(false)
}

/// True only when the user pressed the button that removes. Return does nothing, and Escape
/// cancels.
#[cfg(target_os = "macos")]
fn dialog(q: &Question) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::*;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    let Some(mtm) = MainThreadMarker::new() else { return false };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&q.title));
    alert.setInformativeText(&NSString::from_str(&q.note));
    let yes = alert.addButtonWithTitle(&NSString::from_str(q.yes));
    yes.setKeyEquivalent(&NSString::from_str(""));
    yes.setHasDestructiveAction(true);
    let no = alert.addButtonWithTitle(&NSString::from_str(q.no));
    no.setKeyEquivalent(&NSString::from_str("\u{1b}"));

    let lines = q.details.lines().count() as f64;
    let size = NSSize::new(460.0, (lines * 16.0 + 16.0).clamp(80.0, 300.0));
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), size);
    let scroll = NSTextView::scrollableTextView(mtm);
    scroll.setFrame(frame);
    let Some(text) = scroll.documentView().and_then(|v| v.downcast::<NSTextView>().ok()) else { return false };
    text.setEditable(false);
    text.setString(&NSString::from_str(&q.details));
    text.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    if q.rtl {
        text.setBaseWritingDirection(NSWritingDirection::RightToLeft);
        text.setAlignment(NSTextAlignment::Right);
    }
    alert.setAccessoryView(Some(&scroll));
    alert.runModal() == NSAlertFirstButtonReturn
}

#[cfg(not(target_os = "macos"))]
fn dialog(_: &Question) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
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
    struct Fx {
        _tmp: tempfile::TempDir,
        cfg: Config,
        a: PathBuf,
        b: PathBuf,
        ids: Vec<String>,
    }

    fn fx() -> Fx {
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
        let r = sparekit_core::scan(&cfg, &[base.join("src")]).unwrap();
        let id = |p: &PathBuf| r.worktrees.iter().find(|w| &w.path == p && w.removable).expect("removable").id.clone();
        let ids = vec![id(&a), id(&b)];
        Fx { _tmp: tmp, cfg, a, b, ids }
    }

    fn req(ids: &[String]) -> Request {
        Request { verb: Verb::Remove, ids: ids.to_vec(), hebrew: true }
    }

    #[test]
    fn only_the_exact_request_is_one() {
        let p = |s: &str| parse(&Url::parse(s).unwrap());
        let r = p("sparekit:remove?ids=1a2b3c4,5d6e7f8&lang=he").unwrap();
        assert_eq!((r.verb, r.ids.len(), r.hebrew), (Verb::Remove, 2, true));
        assert_eq!(p("sparekit:stop?ids=1a2b3c4").unwrap().verb, Verb::Stop);
        for bad in [
            "sparekit:remove", "sparekit:remove?ids=", "sparekit:remove?ids=a,,b", "sparekit:remove?ids=../x",
            "sparekit:remove?ids=/etc", "sparekit:undo?ids=a", "https://example.com/remove?ids=a",
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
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
        // `b` gets work after the scan: it must not even be in the question.
        std::fs::write(f.b.join("new"), "work").unwrap();
        let mut asked = None;
        let end = run(&f.cfg, &req(&f.ids), |q| { asked = Some(q); true }, |_| {}).unwrap();
        let q = asked.unwrap();
        assert!(q.details.contains("wt-a") && !q.details.contains("wt-b"), "{q:?}");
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
        let back = Request { verb: Verb::Restore, ids: f.ids[..1].to_vec(), hebrew: false };
        let end = run(&f.cfg, &back, |_| false, |_| {}).unwrap();
        assert_eq!(end["state"], "declined");
        assert!(!f.a.exists());
        let mut asked = None;
        let end = run(&f.cfg, &back, |q| { asked = Some(q); true }, |_| {}).unwrap();
        assert!(asked.unwrap().details.contains("wt-a"));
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
