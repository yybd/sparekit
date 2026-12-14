//! A live, read-only page of the latest scan, served on 127.0.0.1.
//!
//! It shows `last-scan.json`, whichever surface wrote it (CLI, MCP, the page itself),
//! and rescans every few minutes. It cannot remove anything: removal stays in the
//! CLI and the MCP server, where the user confirms it.

use crate::config::{home, Config};
use crate::scan::scan;
use crate::state::State;
use crate::util::{free_bytes, now_secs};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 7311;
const PAGE: &str = include_str!("page.html");

#[derive(Default)]
struct Status {
    scanning: bool,
    last_error: Option<String>,
    next_scan_at: u64,
    every_secs: u64,
}

/// Start the page in background threads. Returns its URL. Tries `port`, then any free port.
pub fn start(cfg: &Config, port: u16, every: Duration) -> Result<String, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|e| format!("can't open a local port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let every = every.as_secs().max(60);
    let status = Arc::new(Mutex::new(Status {
        every_secs: every,
        ..Default::default()
    }));
    let (tx, rx) = mpsc::channel::<()>();

    let scan_cfg = cfg.clone();
    let st = status.clone();
    thread::spawn(move || {
        let state = State::new(&scan_cfg.state_dir);
        let mut wait = match state.load_scan() {
            Ok(r) => every.saturating_sub(now_secs().saturating_sub(r.scanned_at)),
            Err(_) => 0,
        };
        loop {
            if wait > 0 {
                st.lock().unwrap().next_scan_at = now_secs() + wait;
                match rx.recv_timeout(Duration::from_secs(wait)) {
                    Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            while rx.try_recv().is_ok() {}
            st.lock().unwrap().scanning = true;
            let roots = state
                .load_scan()
                .ok()
                .map(|r| r.roots)
                .filter(|r| !r.is_empty())
                .unwrap_or_else(Config::default_roots);
            let result = scan(&scan_cfg, &roots);
            let mut s = st.lock().unwrap();
            s.scanning = false;
            s.last_error = result.err();
            wait = every;
        }
    });

    let state_dir = cfg.state_dir.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = handle(stream, port, &status, &tx, &State::new(&state_dir));
        }
    });
    Ok(format!("http://127.0.0.1:{port}/"))
}

fn handle(
    mut s: TcpStream,
    port: u16,
    status: &Mutex<Status>,
    tx: &Sender<()>,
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
        ("GET", "/api/state") => {
            let report: Value = state
                .load_scan()
                .ok()
                .and_then(|r| serde_json::to_value(r).ok())
                .unwrap_or(Value::Null);
            let st = status.lock().unwrap();
            let body = json!({
                "now": now_secs(),
                "home": home(),
                "scanning": st.scanning,
                "last_error": st.last_error,
                "next_scan_at": st.next_scan_at,
                "every_secs": st.every_secs,
                "free_bytes": free_bytes(&home()),
                "report": report,
            });
            drop(st);
            respond(&mut s, "200 OK", "application/json", &body.to_string())
        }
        // The custom header forces a CORS preflight, which this server never grants,
        // so no other web page can trigger a scan.
        ("POST", "/api/rescan") if marked => {
            let _ = tx.send(());
            status.lock().unwrap().scanning = true;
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
