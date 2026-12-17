//! The sparekit desktop app: the core's live page in a window, its scans on a timer, and a
//! menu bar item with the total that is safe to remove.
//!
//! The window shows the same page `sparekit serve` does, from the same local server. The
//! page is given no access to this process (no Tauri commands, no capabilities). It can ask
//! for a removal, which the user confirms in a native dialog: see `act`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod act;
mod dialog;

use sparekit_core::util::{human, now_secs};
use sparekit_core::{contact, web, Config, State};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};
use sparekit_core::words::{self, Words};

/// Between scans while someone is looking at the page, and while only the menu bar item is
/// there: a scan takes a minute or more of work on a full disk.
const OPEN: Duration = Duration::from_secs(5 * 60);
const BACKGROUND: Duration = Duration::from_secs(60 * 60);

const WINDOW: &str = "main";

fn main() {
    use_shell_tools();
    let cfg = Config::from_env();
    let page = match web::start(&cfg, web::DEFAULT_PORT, OPEN, Some(std::sync::Arc::new(act::ask)), "app") {
        Ok(p) => p,
        Err(e) => {
            eprintln!("sparekit: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = page.announce() {
        eprintln!("sparekit: agents won't find this page: {e}");
    }

    let app = tauri::Builder::default()
        .manage(page)
        .setup(move |app| {
            act::ready(app.handle());
            let menu_bar = MenuBar::build(app.handle())?;
            let state = State::new(&cfg.state_dir);
            let handle = app.handle().clone();
            std::thread::spawn(move || menu_bar.keep_fresh(&handle, &state));
            show(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app can't start");

    app.run(|app, event| match event {
        RunEvent::WindowEvent { event: WindowEvent::Destroyed, .. } => hidden(app),
        // The last window closed: stay in the menu bar. Quit sends a code, and goes through.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => {
            sparekit_core::ask::finish();
            app.state::<web::Page>().withdraw();
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show(app),
        _ => {}
    });
}

/// An app opened from Finder gets a bare PATH. git may need tools from Homebrew (git-lfs
/// as a filter, for one); without them it can't judge a worktree.
fn use_shell_tools() {
    let mut path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".into());
    for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !path.split(':').any(|p| p == dir) {
            path.push(':');
            path.push_str(dir);
        }
    }
    // Before any other thread exists.
    std::env::set_var("PATH", path);
}

/// Open the window, or bring it to the front.
fn show(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let page = app.state::<web::Page>();
    page.set_every(OPEN);
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let url: Url = match page.url().parse() {
        Ok(u) => u,
        Err(_) => return,
    };
    let home = url.origin();
    let built = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::External(url))
        .title("sparekit")
        .inner_size(1180.0, 800.0)
        .min_inner_size(560.0, 420.0)
        .on_navigation(move |to| {
            if to.origin() == home {
                return true;
            }
            // Anything else belongs in the browser, not in this window.
            if matches!(to.scheme(), "http" | "https") {
                let _ = Command::new("open").arg(to.as_str()).spawn();
            } else {
                open_mail(to.as_str());
            }
            false
        })
        .build();
    match built {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => eprintln!("sparekit: can't open the window: {e}"),
    }
}

/// The window is gone: no Dock icon, and scans once an hour.
fn hidden(app: &AppHandle) {
    app.state::<web::Page>().set_every(BACKGROUND);
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

struct MenuBar {
    tray: TrayIcon,
    safe: MenuItem<Wry>,
    scanned: MenuItem<Wry>,
    scan: MenuItem<Wry>,
    words: &'static Words,
}

impl MenuBar {
    fn build(app: &AppHandle) -> tauri::Result<Self> {
        let words = words::for_locale(sys_locale::get_locale().as_deref());
        let fact = |id: &str| MenuItemBuilder::with_id(id, "…").enabled(false).build(app);
        let safe = fact("safe")?;
        let scanned = fact("scanned")?;
        let scan = MenuItemBuilder::with_id("scan", &words.app.scan_now).build(app)?;
        let menu = MenuBuilder::new(app)
            .items(&[&safe, &scanned])
            .separator()
            .text("open", &words.app.open)
            .item(&scan)
            .text("copy", &words.app.copy_command)
            .text("contact", &words.app.contact)
            .separator()
            .text("quit", &words.app.quit)
            .build()?;
        let tray = TrayIconBuilder::with_id("main")
            .icon_templated(tauri::include_image!("icons/menubar.png"))
            .tooltip("sparekit")
            .menu(&menu)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "open" => show(app),
                "scan" => app.state::<web::Page>().rescan(),
                "copy" => copy(&web::mcp_command()),
                "contact" => {
                    let w = words::for_locale(sys_locale::get_locale().as_deref());
                    open_mail(&contact::mailto(contact::Topic::Support, w, "app"));
                }
                "quit" => app.exit(0),
                _ => {}
            })
            .build(app)?;
        Ok(Self { tray, safe, scanned, scan, words })
    }

    /// Follow the saved scan, whoever made it: this app, the CLI or an agent.
    fn keep_fresh(&self, app: &AppHandle, state: &State) {
        let file = state.dir().join("last-scan.json");
        let mut seen: Option<SystemTime> = None;
        let mut at: Option<u64> = None;
        let mut shown = (String::new(), false);
        loop {
            let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            if changed != seen || seen.is_none() {
                seen = changed;
                let totals = state.load_scan().ok().map(|r| (r.scanned_at, r.totals));
                at = totals.as_ref().map(|t| t.0);
                let (title, line) = match &totals {
                    Some((_, t)) => {
                        let size = human(t.removable_frees_bytes.unwrap_or(t.removable_bytes));
                        (size.clone(), self.words.safe(t.removable_count, &size))
                    }
                    None => (String::new(), self.words.app.no_scan.to_string()),
                };
                let _ = self.tray.set_title(Some(title));
                let _ = self.safe.set_text(line);
            }
            let scanning = app.state::<web::Page>().scanning();
            let text = if scanning {
                self.words.app.scanning.to_string()
            } else {
                at.map(|t| self.words.scanned(now_secs().saturating_sub(t))).unwrap_or_default()
            };
            if shown != (text.clone(), scanning) {
                let _ = self.scanned.set_text(&text);
                let _ = self.scan.set_enabled(!scanning);
                shown = (text, scanning);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Open the user's mail program on a message to sparekit's makers, and on nothing else:
/// the page may ask for a link, and only this address is opened.
fn open_mail(link: &str) {
    if link.starts_with(&format!("mailto:{}?", contact::ADDRESS)) {
        let _ = Command::new("open").arg(link).spawn();
    }
}

fn copy(text: &str) {
    let child = Command::new("pbcopy")
        .env("LC_CTYPE", "UTF-8") // Otherwise a path that isn't ASCII comes out wrong.
        .stdin(Stdio::piped())
        .spawn();
    if let Ok(mut c) = child {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(text.as_bytes());
        }
        let _ = c.wait();
    }
}
