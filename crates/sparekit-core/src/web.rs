//! A live, read-only page of the latest scan, served on 127.0.0.1.
//!
//! It shows `last-scan.json`, whichever surface wrote it (CLI, MCP, the page itself),
//! and rescans every few minutes. It cannot remove anything: removal stays in the
//! CLI, the MCP server and the desktop app, where the user confirms it.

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

/// Where the desktop app says its page is, in the state folder: `{"url", "id"}`.
const ANNOUNCED: &str = "page.json";

#[derive(Default)]
struct Status {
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
    let server = std::env::current_exe()
        .ok()
        .map(|e| e.with_file_name("sparekit-mcp"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| home().join(".cargo/bin/sparekit-mcp"));
    format!("claude mcp add --scope user sparekit -- {}", shell_word(&server.to_string_lossy()))
}

fn shell_word(s: &str) -> String {
    if s.chars().all(|c| c.is_alphanumeric() || "/._-+@".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Start the page in background threads. Tries `port`, then any free port.
pub fn start(cfg: &Config, port: u16, every: Duration) -> Result<Page, String> {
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

    let state_dir = cfg.state_dir.clone();
    let id = page.id.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = handle(stream, port, &id, &status, &tx, &State::new(&state_dir));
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

fn handle(
    mut s: TcpStream,
    port: u16,
    id: &str,
    status: &Mutex<Status>,
    tx: &Sender<Wake>,
    state: &State,
) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        let n = s.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let req = String::from_utf8_lossy(&buf);
    let mut lines = req.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut host = "";
    let mut marked = false;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => host = v.trim(),
                "x-sparekit" => marked = v.trim() == "1",
                _ => {}
            }
        }
    }
    // Only this machine's own address: a page elsewhere can't reach it by DNS rebinding.
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !allowed.iter().any(|a| a == host) {
        return respond(&mut s, "403 Forbidden", "text/plain", "forbidden");
    }
    match (method, path) {
        ("GET", "/") => respond(&mut s, "200 OK", "text/html; charset=utf-8", PAGE),
        ("GET", "/api/id") => respond(&mut s, "200 OK", "text/plain", id),
        ("GET", "/api/state") => {
            let report: Value = state
                .load_scan()
                .ok()
                .and_then(|r| serde_json::to_value(r).ok())
                .unwrap_or(Value::Null);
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
                "mcp_command": mcp_command(),
                "report": report,
                // What was removed, what was checked then, and what came back.
                "history": crate::proof::history(&Config::isolated(state.dir().to_path_buf())).unwrap_or_default(),
            });
            drop(st);
            respond(&mut s, "200 OK", "application/json", &body.to_string())
        }
        // The custom header forces a CORS preflight, which this server never grants,
        // so no other web page can trigger a scan.
        ("POST", "/api/rescan") if marked => {
            ask_scan(status, tx);
            respond(&mut s, "202 Accepted", "application/json", "{}")
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found"),
    }
}

fn respond(s: &mut TcpStream, code: &str, ctype: &str, body: &str) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
         script-src 'unsafe-inline'; connect-src 'self'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page whose state folder already holds a fresh scan, so its timer never fires.
    fn page(dir: &Path) -> Page {
        let cfg = Config::isolated(dir.to_path_buf());
        let r = crate::ScanReport { scanned_at: now_secs(), ..Default::default() };
        State::new(dir).save_scan(&r).unwrap();
        start(&cfg, 0, Duration::from_secs(3600)).unwrap()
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
            scanned_at: old,
            roots: vec![roots.path().to_path_buf()],
            ..Default::default()
        };
        let state = State::new(dir.path());
        state.save_scan(&r).unwrap();
        let p = start(&cfg, 0, Duration::from_secs(3600)).unwrap();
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
            scanned_at: old,
            roots: vec![dir.path().to_path_buf()],
            ..Default::default()
        };
        state.save_scan(&r).unwrap();
        let cfg = Config::isolated(dir.path().to_path_buf());
        let app = start(&cfg, 0, Duration::from_secs(3600)).unwrap();
        app.announce().unwrap();
        // Overdue by its own clock, but the app's page answers.
        let other = start(&cfg, 0, Duration::from_secs(60)).unwrap();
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

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(shell_word("/Applications/sparekit.app/x"), "/Applications/sparekit.app/x");
        assert_eq!(shell_word("/My Apps/it's"), "'/My Apps/it'\\''s'");
    }
}
