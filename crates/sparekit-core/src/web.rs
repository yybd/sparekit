//! A live page of the latest scan, served on 127.0.0.1.
//!
//! It shows `last-scan.json`, whichever surface wrote it (CLI, MCP, the page itself),
//! and rescans every few minutes. The page can ask for a removal, a stop or a restore by
//! naming ids (`POST /api/act`); the answer that counts is given in a dialog of the system
//! that this process opens (`crate::ask`), never by the page.

use crate::config::{home, Config};
use crate::memory::memory_now;
use crate::scan::scan;
use crate::state::State;
use crate::util::{disk_bytes, now_secs};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_PORT: u16 = 7311;
const PAGE: &str = include_str!("page.html");
/// The app's icon, for the page and the browser's tab.
const ICON: &[u8] = include_bytes!("icon.png");
/// Where the page's texts go.
const LANGS_MARK: &str = "/*LANGS*/{}";
/// Where the page's key goes when it is served.
const KEY_MARK: &str = "__SPAREKIT_KEY__";

/// Where the desktop app says its page is, in the state folder: `{"url", "id"}`.
const ANNOUNCED: &str = "page.json";

/// How the program that runs the page puts a question to the user.
pub type Asker = Arc<dyn Fn(crate::ask::Question) -> bool + Send + Sync>;

/// The alert `sparekit serve` and the MCP server use, when there is a screen to show it on.
pub fn system_asker() -> Option<Asker> {
    crate::ask::can_ask_system().then(|| Arc::new(|q| crate::ask::system_dialog(&q)) as Asker)
}

/// What only a page served by this process knows. Read from the system's random source;
/// without one the page can't ask for anything.
fn new_key() -> Option<String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

#[derive(Default)]
struct Status {
    /// Where the page's last request stands, and a count that grows with every change.
    act: Option<Value>,
    act_stamp: u64,
    scanning: bool,
    last_error: Option<String>,
    next_scan_at: u64,
    every_secs: u64,
}

enum Wake {
    /// The user asked for a scan.
    Scan,
    /// The time between scans changed.
    Reschedule,
}

/// A running page: its address, and its scans.
pub struct Page {
    url: String,
    id: String,
    state_dir: PathBuf,
    status: Arc<Mutex<Status>>,
    tx: Sender<Wake>,
}

impl Page {
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Scan now, whatever the timer says.
    pub fn rescan(&self) {
        ask_scan(&self.status, &self.tx);
    }

    pub fn scanning(&self) -> bool {
        self.status.lock().unwrap().scanning
    }

    /// Change the time between scans. A last scan older than that is due at once.
    pub fn set_every(&self, every: Duration) {
        self.status.lock().unwrap().every_secs = every.as_secs().max(60);
        let _ = self.tx.send(Wake::Reschedule);
    }

    /// Make this the page other sparekit processes point to, instead of their own.
    pub fn announce(&self) -> Result<(), String> {
        let text = json!({"url": self.url, "id": self.id}).to_string();
        State::new(&self.state_dir).write(ANNOUNCED, &text)
    }

    /// Take the announcement back, unless another page has replaced it.
    pub fn withdraw(&self) {
        if read_announced(&self.state_dir).is_some_and(|(_, id)| id == self.id) {
            let _ = std::fs::remove_file(self.state_dir.join(ANNOUNCED));
        }
    }
}

fn ask_scan(status: &Mutex<Status>, tx: &Sender<Wake>) {
    status.lock().unwrap().scanning = true;
    let _ = tx.send(Wake::Scan);
}

fn read_announced(state_dir: &Path) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(state_dir.join(ANNOUNCED)).ok()?).ok()?;
    Some((v.get("url")?.as_str()?.to_string(), v.get("id")?.as_str()?.to_string()))
}

/// The desktop app's page, if it really answers now: what listens on that port must know
/// the id written in the state folder. A leftover file or another program doesn't count.
pub fn announced(state_dir: &Path) -> Option<String> {
    answering(state_dir).map(|(url, _)| url)
}

/// The announced page that answers, and its id.
fn answering(state_dir: &Path) -> Option<(String, String)> {
    let (url, id) = read_announced(state_dir)?;
    let port: u16 = url.strip_prefix("http://127.0.0.1:")?.strip_suffix('/')?.parse().ok()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(s, "GET /api/id HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").ok()?;
    let mut reply = String::new();
    s.take(4096).read_to_string(&mut reply).ok()?;
    let (head, body) = reply.split_once("\r\n\r\n")?;
    (head.starts_with("HTTP/1.1 200 ") && body == id).then_some((url, id))
}

/// The command that connects Claude Code to the MCP server that came with this program,
/// or to the one `cargo install` puts in place.
pub fn mcp_command() -> String {
    format!("claude mcp add --scope user sparekit -- {}", shell_word(&mcp_server().to_string_lossy()))
}

fn mcp_server() -> PathBuf {
    std::env::current_exe()
        .ok()
        .map(|e| e.with_file_name("sparekit-mcp"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| home().join(".cargo/bin/sparekit-mcp"))
}

pub(crate) fn shell_word(s: &str) -> String {
    if s.chars().all(|c| c.is_alphanumeric() || "/._-+@".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Start the page in background threads. Tries `port`, then any free port. With an `asker`
/// the page can ask for removals; `via` names this program in the log.
pub fn start(cfg: &Config, port: u16, every: Duration, asker: Option<Asker>, via: &'static str) -> Result<Page, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|e| format!("can't open a local port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let status = Arc::new(Mutex::new(Status {
        every_secs: every.as_secs().max(60),
        ..Default::default()
    }));
    let (tx, rx) = mpsc::channel::<Wake>();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let page = Page {
        url: format!("http://127.0.0.1:{port}/"),
        id: format!("{}-{nanos}", std::process::id()),
        state_dir: cfg.state_dir.clone(),
        status: status.clone(),
        tx: tx.clone(),
    };

    let scan_cfg = cfg.clone();
    let st = status.clone();
    let my_id = page.id.clone();
    thread::spawn(move || scan_loop(&scan_cfg, &my_id, &st, &rx));

    let id = page.id.clone();
    let doer = Arc::new(Doer { cfg: cfg.clone(), key: new_key().filter(|_| asker.is_some()), asker, via });
    thread::spawn(move || {
        let state = State::new(&doer.cfg.state_dir);
        for stream in listener.incoming().flatten() {
            let _ = handle(stream, port, &id, &status, &tx, &state, &doer);
        }
    });
    Ok(page)
}

/// Scan when asked, and when the last scan, whoever made it, is older than the interval.
fn scan_loop(cfg: &Config, my_id: &str, st: &Mutex<Status>, rx: &Receiver<Wake>) {
    let state = State::new(&cfg.state_dir);
    // When this loop last scanned (or left it to the app), so a failing scan isn't
    // retried at once.
    let mut tried = 0;
    loop {
        let scanned = state.load_scan().map(|r| r.scanned_at).unwrap_or(0);
        let now = now_secs();
        let wait = {
            let mut s = st.lock().unwrap();
            // A clock that went back must not push the next scan far away.
            let due = scanned.max(tried).min(now) + s.every_secs;
            s.next_scan_at = due;
            due.saturating_sub(now)
        };
        let asked = match rx.recv_timeout(Duration::from_secs(wait)) {
            Ok(Wake::Scan) => true,
            Ok(Wake::Reschedule) => continue,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !asked {
            let newer = state.load_scan().map(|r| r.scanned_at).unwrap_or(0);
            if newer > scanned {
                continue;
            }
            // The desktop app keeps the scan fresh: one timer for the whole machine.
            // The id comes from the page that answered: a file left by a killed app can be
            // replaced by this one's own while it is being checked.
            if answering(&cfg.state_dir).is_some_and(|(_, id)| id != my_id) {
                tried = now_secs();
                continue;
            }
        }
        st.lock().unwrap().scanning = true;
        let now_cfg = cfg.current();
        // Roots the user set win; else the last scan's (a CLI scan may have named some).
        let roots = Some(now_cfg.roots.clone())
            .filter(|r| !r.is_empty())
            .or_else(|| state.load_scan().ok().map(|r| r.roots).filter(|r| !r.is_empty()))
            .unwrap_or_else(|| now_cfg.scan_roots());
        let result = scan(&now_cfg, &roots);
        tried = now_secs();
        // Requests made during the scan were answered by it; a new interval is read above.
        while rx.try_recv().is_ok() {}
        let mut s = st.lock().unwrap();
        s.scanning = false;
        s.last_error = result.err();
    }
}

/// What a request to act needs.
struct Doer {
    cfg: Config,
    /// None: this page can't ask for anything.
    key: Option<String>,
    asker: Option<Asker>,
    via: &'static str,
}

enum Asked {
    Act(crate::ask::Request),
    Rules(crate::ask::RulesRequest),
}

/// Check, ask and act in the background; the page follows through `/api/state`.
fn act(doer: &Arc<Doer>, req: Asked, status: &Arc<Mutex<Status>>, tx: &Sender<Wake>) {
    let (doer, status, tx) = (doer.clone(), status.clone(), tx.clone());
    thread::spawn(move || {
        let tell = |v: Value| {
            let mut s = status.lock().unwrap();
            s.act_stamp += 1;
            s.act = Some(v);
        };
        let ask = |q| doer.asker.as_ref().is_some_and(|a| a(q));
        let cfg = doer.cfg.current();
        let end = match &req {
            Asked::Act(r) => crate::ask::run(&cfg, r, ask, tell).unwrap_or_else(|e| json!({"state": "error", "why": e})),
            Asked::Rules(r) => crate::ask::change_rules(&cfg, r, ask, tell)
                .unwrap_or_else(|e| json!({"verb": "rules", "state": "error", "why": e})),
        };
        let changed = end["done"].as_array().is_some_and(|d| !d.is_empty());
        crate::ask::end();
        tell(end);
        if changed {
            ask_scan(&status, &tx);
        }
    });
}

fn handle(
    mut s: TcpStream,
    port: u16,
    id: &str,
    status: &Arc<Mutex<Status>>,
    tx: &Sender<Wake>,
    state: &State,
    doer: &Arc<Doer>,
) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let ends = |b: &[u8]| b.windows(4).position(|w| w == b"\r\n\r\n");
    while ends(&buf).is_none() && buf.len() < 16 * 1024 {
        let n = s.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head_len = ends(&buf).map(|i| i + 4).unwrap_or(buf.len());
    let mut body = buf.split_off(head_len);
    let req = String::from_utf8_lossy(&buf);
    let mut lines = req.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut host = "";
    let mut marked = false;
    let (mut key, mut origin, mut length) = ("", None, 0usize);
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => host = v.trim(),
                "x-sparekit" => marked = v.trim() == "1",
                "x-sparekit-key" => key = v.trim(),
                "origin" => origin = Some(v.trim()),
                "content-length" => length = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    // Only this machine's own address: a page elsewhere can't reach it by DNS rebinding.
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !allowed.iter().any(|a| a == host) {
        return refuse(&mut s, "403 Forbidden", "text/plain", "forbidden");
    }
    match (method, path) {
        // The key is in the page itself: another site can load this page but never read it.
        ("GET", "/") => respond(&mut s, "200 OK", "text/html; charset=utf-8", PAGE.replace(LANGS_MARK, crate::words::for_page()).replace(KEY_MARK, doer.key.as_deref().unwrap_or(""))),
        ("GET", "/icon.png") => respond(&mut s, "200 OK", "image/png", ICON),
        // The page asks for a removal, a stop, a restore or a change of a rule. It must be this process's own
        // page (the key, and no foreign origin), and even then nothing happens before the
        // user answers the dialog this process opens.
        ("POST", "/api/act" | "/api/rules") => {
            let ours = doer.key.as_deref().is_some_and(|k| !key.is_empty() && k == key)
                && origin.is_none_or(|o| allowed.iter().any(|a| o == format!("http://{a}")));
            if !ours {
                return refuse(&mut s, "403 Forbidden", "text/plain", "forbidden");
            }
            if length > 64 * 1024 {
                return refuse(&mut s, "413 Payload Too Large", "text/plain", "too large");
            }
            while body.len() < length {
                let n = s.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..n]);
            }
            body.truncate(length);
            let text = String::from_utf8_lossy(&body);
            let (first, req) = if path == "/api/rules" {
                (json!({"verb": "rules", "state": "checking"}), crate::ask::RulesRequest::parse(&text, doer.via).map(Asked::Rules))
            } else {
                (json!({"state": "checking"}), crate::ask::Request::parse(&text, doer.via).map(Asked::Act))
            };
            let Some(req) = req else {
                return respond(&mut s, "400 Bad Request", "text/plain", "not a request");
            };
            if !crate::ask::begin() {
                return respond(&mut s, "409 Conflict", "text/plain", "another request is open");
            }
            {
                let mut st = status.lock().unwrap();
                st.act_stamp += 1;
                st.act = Some(first);
            }
            act(doer, req, status, tx);
            respond(&mut s, "202 Accepted", "application/json", "{}")
        }
        ("GET", "/api/id") => respond(&mut s, "200 OK", "text/plain", id),
        ("GET", "/api/state") => {
            // Only a scan of this computer, by this version: another is not shown, and the
            // next scan replaces it.
            let report: Value = state
                .scan_to_act_on()
                .ok()
                .and_then(|r| serde_json::to_value(r).ok())
                .unwrap_or(Value::Null);
            let cfg = doer.cfg.current();
            let bin = bin(&cfg);
            let st = status.lock().unwrap();
            let disk = disk_bytes(&home());
            let body = json!({
                "now": now_secs(),
                "home": home(),
                "scanning": st.scanning,
                "last_error": st.last_error,
                "next_scan_at": st.next_scan_at,
                "every_secs": st.every_secs,
                "free_bytes": disk.map(|d| d.0),
                "disk_bytes": disk.map(|d| d.1),
                "memory": memory_now(),
                "trash": crate::trash::look(&bin.0),
                // Set on a machine with no trash: what is removed waits in sparekit's own
                // folder this many days, and is then deleted.
                "own_trash_days": bin.1.then_some(cfg.hold_days),
                // What this system is called and asks with, for the texts that name them, and
                // the kinds this machine has no source for, which the page doesn't name.
                "system": {"os": crate::platform::OS, "lists_open": crate::platform::LISTS_OPEN, "services": crate::platform::LISTS_SERVICES, "no_source": cfg.no_source()},
                "agents": crate::interfaces::mcp::links(&home(), &mcp_server()),
                // Whether this page can ask for removals, and where its last request stands.
                "can_act": doer.key.is_some(),
                "act": st.act,
                "act_stamp": st.act_stamp,
                "report": report,
                // The rules as the settings say now; the report has the ones it was made with.
                "rules": crate::settings::now(state.dir()).ok(),
                "kinds_off": crate::settings::kinds_off(state.dir()).ok(),
                // What every module declares, read from the code: the modules view puts it
                // beside how each did in the report's `modules`.
                "modules": crate::modules::declared(&cfg),
                "mail": mail(doer.via),
                // What was removed, what was checked then, and what came back.
                "history": crate::proof::history(&Config::isolated(state.dir().to_path_buf())).unwrap_or_default(),
            });
            drop(st);
            respond(&mut s, "200 OK", "application/json", body.to_string())
        }
        // The custom header forces a CORS preflight, which this server never grants,
        // so no other web page can trigger a scan.
        ("POST", "/api/rescan") if marked => {
            ask_scan(status, tx);
            respond(&mut s, "202 Accepted", "application/json", "{}")
        }
        // Which programs hold each part of the memory, when the person opens one. It reads
        // every process, so it needs the header too: no other page can make it run.
        ("GET", "/api/memory") if marked => {
            let body = json!({ "now": now_secs(), "programs": crate::memory::shares() });
            respond(&mut s, "200 OK", "application/json", body.to_string())
        }
        // Shows it in Finder, and nothing else: emptying it is the person's to do.
        ("POST", "/api/open-trash") if marked => {
            crate::platform::show(&bin(&doer.cfg.current()).0);
            respond(&mut s, "202 Accepted", "application/json", "{}")
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found"),
    }
}

/// An answer given before the request's body was read. Closing on unread bytes resets the
/// connection and the other side may lose the answer, so what is still coming is read first.
fn refuse(s: &mut TcpStream, code: &str, ctype: &str, body: &str) -> std::io::Result<()> {
    respond(s, code, ctype, body)?;
    s.shutdown(std::net::Shutdown::Write)?;
    s.set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut rest = [0u8; 4096];
    for _ in 0..32 {
        if !matches!(s.read(&mut rest), Ok(n) if n > 0) {
            break;
        }
    }
    Ok(())
}

fn respond(s: &mut TcpStream, code: &str, ctype: &str, body: impl AsRef<[u8]>) -> std::io::Result<()> {
    let body = body.as_ref();
    write!(
        s,
        "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; \
         script-src 'unsafe-inline'; connect-src 'self'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)
}

/// The links that open a mail to sparekit's makers, per language and topic.
fn mail(via: &str) -> serde_json::Value {
    use crate::contact::{mailto, Topic};
    let per = |w| json!({"support": mailto(Topic::Support, w, via), "feedback": mailto(Topic::Feedback, w, via)});
    let mut out: serde_json::Map<String, Value> = crate::words::all().iter().map(|w| (w.lang.to_string(), per(w))).collect();
    out.insert("address".into(), crate::contact::ADDRESS.into());
    Value::Object(out)
}

/// Where removed things wait, and whether that is sparekit's own holding folder: the
/// user's trash where there is one. No folder at all when the system has neither.
fn bin(cfg: &Config) -> (std::path::PathBuf, bool) {
    crate::own_trash::bin(cfg).map(|(d, held)| (d.to_path_buf(), held)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page whose state folder already holds a fresh scan, so its timer never fires.
    fn page(dir: &Path) -> Page {
        let cfg = Config::isolated(dir.to_path_buf());
        let r = crate::ScanReport { version: crate::model::REPORT_VERSION, scanned_at: now_secs(), ..Default::default() };
        State::new(dir).save_scan(&r).unwrap();
        start(&cfg, 0, Duration::from_secs(3600), None, "page").unwrap()
    }

    #[test]
    fn announced_only_while_the_page_answers() {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path());
        assert_eq!(announced(dir.path()), None);
        p.announce().unwrap();
        assert_eq!(announced(dir.path()).as_deref(), Some(p.url()));
        p.withdraw();
        assert_eq!(announced(dir.path()), None);
    }

    #[test]
    fn a_leftover_announcement_is_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path());
        // Right port, another page's id: what a file left by an earlier run looks like.
        let stale = json!({"url": p.url(), "id": "1-1"}).to_string();
        std::fs::write(dir.path().join(ANNOUNCED), stale).unwrap();
        assert_eq!(announced(dir.path()), None);
        // Not this page's file, so withdrawing leaves it alone.
        p.withdraw();
        assert!(dir.path().join(ANNOUNCED).exists());
        // Never anything but this machine.
        let away = json!({"url": "http://example.com:80/", "id": p.id}).to_string();
        std::fs::write(dir.path().join(ANNOUNCED), away).unwrap();
        assert_eq!(announced(dir.path()), None);
    }

    #[test]
    fn a_shorter_interval_makes_an_old_scan_due() {
        let dir = tempfile::tempdir().unwrap();
        let roots = tempfile::tempdir().unwrap();
        let cfg = Config::isolated(dir.path().to_path_buf());
        let old = now_secs() - 600;
        let r = crate::ScanReport {
            version: crate::model::REPORT_VERSION,
            scanned_at: old,
            roots: vec![roots.path().to_path_buf()],
            ..Default::default()
        };
        let state = State::new(dir.path());
        state.save_scan(&r).unwrap();
        let p = start(&cfg, 0, Duration::from_secs(3600), None, "page").unwrap();
        thread::sleep(Duration::from_millis(300));
        assert_eq!(state.load_scan().unwrap().scanned_at, old);
        p.set_every(Duration::from_secs(300));
        for _ in 0..100 {
            if state.load_scan().unwrap().scanned_at > old {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("no scan after the interval got shorter");
    }

    #[test]
    fn the_timer_rests_while_the_app_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::new(dir.path());
        let old = now_secs() - 600;
        let r = crate::ScanReport {
            version: crate::model::REPORT_VERSION,
            scanned_at: old,
            roots: vec![dir.path().to_path_buf()],
            ..Default::default()
        };
        state.save_scan(&r).unwrap();
        let cfg = Config::isolated(dir.path().to_path_buf());
        let app = start(&cfg, 0, Duration::from_secs(3600), None, "page").unwrap();
        app.announce().unwrap();
        // Overdue by its own clock, but the app's page answers.
        let other = start(&cfg, 0, Duration::from_secs(60), None, "page").unwrap();
        thread::sleep(Duration::from_secs(2));
        assert_eq!(state.load_scan().unwrap().scanned_at, old);
        // Asked for, it scans all the same.
        other.rescan();
        for _ in 0..100 {
            if state.load_scan().unwrap().scanned_at > old {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("no scan when asked");
    }

    /// One request to the page's server: the status line's code, and the body.
    fn http(p: &Page, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
        let port = p.url().trim_end_matches('/').rsplit(':').next().unwrap().to_string();
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n", body.len());
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        write!(s, "{req}\r\n{body}").unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
    }

    fn key_of(p: &Page) -> String {
        let (_, html) = http(p, "GET", "/", &[], "");
        let at = html.find("const KEY = \"").expect("the page carries its key") + 13;
        html[at..].split('"').next().unwrap().to_string()
    }

    #[cfg(unix)]
    fn wait_for(p: &Page, state: &str) -> Value {
        for _ in 0..200 {
            let v: Value = serde_json::from_str(&http(p, "GET", "/api/state", &[], "").1).unwrap();
            if v["act"]["state"] == state {
                return v["act"].clone();
            }
            thread::sleep(Duration::from_millis(50));
        }
        panic!("the request never reached {state}");
    }

    #[test]
    fn a_page_with_nobody_to_ask_can_ask_for_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path());
        assert_eq!(key_of(&p), "");
        let v: Value = serde_json::from_str(&http(&p, "GET", "/api/state", &[], "").1).unwrap();
        assert_eq!(v["can_act"], false);
        // The kinds this machine has no source for, which the page leaves out: a made-up
        // machine with no Xcode and no simulators has none of theirs.
        let none: Vec<&str> = v["system"]["no_source"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
        assert!(none.contains(&"sim-device") && none.contains(&"xcode-derived"), "{none:?}");
        let body = r#"{"verb":"remove","ids":["1a2b3c4"]}"#;
        assert_eq!(http(&p, "POST", "/api/act", &[("X-Sparekit-Key", "")], body).0, 403);
    }

    #[test]
    fn who_holds_the_memory_is_read_only_for_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path());
        assert_eq!(http(&p, "GET", "/api/memory", &[], "").0, 404, "another page can't make it read every process");
        let (code, body) = http(&p, "GET", "/api/memory", &[("X-Sparekit", "1")], "");
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert!(v["programs"]["ram"].as_array().is_some_and(|r| !r.is_empty()), "{v}");
    }

    #[test]
    #[cfg(unix)]
    fn the_page_asks_and_only_the_users_answer_removes() {
        let f = crate::ask::tests::fx();
        let answer = Arc::new(Mutex::new(false));
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let (a, s) = (answer.clone(), seen.clone());
        let asker: Asker = Arc::new(move |q| {
            s.lock().unwrap().push(q.details());
            *a.lock().unwrap()
        });
        let p = start(&f.cfg, 0, Duration::from_secs(3600), Some(asker), "page").unwrap();
        let key = key_of(&p);
        assert_eq!(key.len(), 32);
        let body = json!({"verb": "remove", "ids": [f.ids[0]]}).to_string();
        let origin = p.url().trim_end_matches('/').to_string();

        // Not this page: no key, a wrong key, or another site with the right key.
        for headers in [vec![], vec![("X-Sparekit-Key", "0".repeat(32))], vec![("X-Sparekit-Key", key.clone()), ("Origin", "http://example.com".to_string())]] {
            let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
            assert_eq!(http(&p, "POST", "/api/act", &h, &body).0, 403, "{h:?}");
        }
        // This page, but not a request.
        let ours = [("X-Sparekit-Key", key.as_str()), ("Origin", origin.as_str())];
        assert_eq!(http(&p, "POST", "/api/act", &ours, r#"{"verb":"remove","ids":["../x"]}"#).0, 400);
        assert!(seen.lock().unwrap().is_empty() && f.a.exists());

        // A rule: stricter is saved, looser waits for the answer, and it is a no for now.
        let rule = |days: u32| json!({"rules": {"build_stale_days": days}}).to_string();
        let have = || crate::settings::now(&f.cfg.state_dir).unwrap().into_iter().find(|r| r.key == "build_stale_days").unwrap().value;
        assert_eq!(http(&p, "POST", "/api/rules", &[], &rule(60)).0, 403);
        assert_eq!(http(&p, "POST", "/api/rules", &ours, &rule(60)).0, 202);
        wait_for(&p, "done");
        assert_eq!((have(), seen.lock().unwrap().len()), (60, 0));
        assert_eq!(http(&p, "POST", "/api/rules", &ours, &rule(5)).0, 202);
        wait_for(&p, "declined");
        assert_eq!((have(), seen.lock().unwrap().len()), (60, 1));
        seen.lock().unwrap().clear();

        // The user says no.
        assert_eq!(http(&p, "POST", "/api/act", &ours, &body).0, 202);
        wait_for(&p, "declined");
        assert!(seen.lock().unwrap()[0].contains("wt-a") && f.a.exists());

        // The user says yes.
        *answer.lock().unwrap() = true;
        assert_eq!(http(&p, "POST", "/api/act", &ours, &body).0, 202);
        let end = wait_for(&p, "done");
        assert_eq!(end["done"], json!([f.ids[0]]));
        assert!(!f.a.exists() && f.b.exists());
        let log = std::fs::read_to_string(f.cfg.state_dir.join("log.jsonl")).unwrap();
        assert!(log.contains("\"via\":\"page\""), "{log}");
    }

    /// What decides must be explained: a new kind or a new rule without its words on the
    /// page fails here. `words` checks that every other language has what English has.
    #[test]
    fn the_page_has_a_way_to_write_to_us() {
        let m = mail("app");
        for w in crate::words::all() {
            for topic in ["support", "feedback"] {
                assert!(m[w.lang][topic].as_str().unwrap().starts_with("mailto:support@"), "{} {topic}", w.lang);
                assert!(w.page.contains_key(&format!("mail_{topic}")));
                assert!(PAGE.contains(&format!("<option value=\"{}\">", w.lang)), "{} can't be chosen", w.lang);
            }
        }
        // The page opens only what the server gave it, and only a mail link.
        assert!(PAGE.contains(r#"startsWith("mailto:")"#));
    }

    #[test]
    fn the_page_explains_every_kind_and_every_rule() {
        let en = &crate::words::for_locale(None).page;
        let said = |key: &str| assert!(en.contains_key(key), "{key} has no words");
        let block = |name: &str| {
            let from = PAGE.find(&format!("const {name} = {{")).unwrap();
            &PAGE[from..from + PAGE[from..].find("};").unwrap()]
        };
        let (kinds, rules) = (block("KINDS_OF"), block("RULES_OF"));
        for kind in crate::provider::kinds().map(|k| k.id) {
            said(&format!("hw_{kind}"));
            assert!(kinds.contains(&format!("\"{kind}\"")), "{kind} is in no tab's explanation");
            said(&format!("kind_{kind}"));
            if !kind.starts_with("proc-") {
                said(&format!("kinds_{kind}"));
            }
        }
        for tab in ["wt", "dev", "build", "ai", "vm", "procs"] {
            said(&format!("hwa_{tab}"));
        }
        let dir = tempfile::tempdir().unwrap();
        // Every rule, the one only a machine with no trash has included.
        let order = PAGE.lines().find(|l| l.starts_with("const RULE_ORDER")).unwrap();
        let all = crate::settings::now_on(dir.path(), Some(dir.path().join("held"))).unwrap();
        assert!(all.iter().any(|r| r.key == "hold_days"));
        for r in all {
            said(&format!("rl_{}", r.key));
            said(&format!("y_{}", r.key));
            let named = format!("\"{}\"", r.key);
            assert!(rules.contains(&named) || order.contains(&named), "{} can't be set on the page", r.key);
        }
        for s in crate::outcome::STAYS {
            said(&format!("stay_{s}"));
            said(&format!("free_{s}"));
        }
    }

    /// A reason the page has no words for would show as a code.
    #[test]
    fn every_fact_has_its_words_on_the_page() {
        let en = &crate::words::for_locale(None).page;
        let src = include_str!("items.rs");
        let from = src.find("pub fn fact_en").unwrap();
        let body = &src[from..from + src[from..].find("_ => page_en(x)").unwrap()];
        // The engine's words, and every provider's.
        let codes: std::collections::BTreeSet<&str> = body
            .lines()
            .filter_map(|l| l.strip_prefix("        \"")?.split_once('"'))
            .filter(|(_, rest)| rest.starts_with(" =>") || rest.starts_with(" if"))
            .map(|(c, _)| c)
            .chain(crate::provider::ALL.iter().flat_map(|p| p.words.iter().map(|w| w.0)))
            .collect();
        assert!(codes.len() > 100, "{}", codes.len());
        let missing: Vec<&str> = codes.into_iter().filter(|c| *c != "cb_build" && !en.contains_key(&format!("f_{c}"))).collect();
        assert!(missing.is_empty(), "{missing:?}");
        for (dir, _) in crate::size::BUILD_DIRS {
            assert!(en.contains_key(&format!("cb_{dir}")), "{dir}");
        }
    }

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(shell_word("/Applications/sparekit.app/x"), "/Applications/sparekit.app/x");
        assert_eq!(shell_word("/My Apps/it's"), "'/My Apps/it'\\''s'");
    }
}
