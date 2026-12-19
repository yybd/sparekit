//! The window's own way of asking: a window of the app, on its main thread.
//!
//! The page asks the local server (`sparekit_core::web`), which checks the ids again and
//! comes here with the question. Only the user's answer in that window removes anything.

use sparekit_core::ask::Question;
use std::sync::OnceLock;
use tauri::AppHandle;

static APP: OnceLock<AppHandle> = OnceLock::new();

/// From here on the app can put a question on screen.
pub fn ready(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// Put the question to the user. No app yet, or no answer, is a no.
pub fn ask(q: Question) -> bool {
    let Some(app) = APP.get() else { return false };
    // Where the app has no window of its own to ask in, the system's dialog asks: it is
    // another program, so it must not hold the main thread while it waits.
    if !crate::dialog::OWN {
        return sparekit_core::ask::system_dialog(&q);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let shown = app.run_on_main_thread(move || {
        let _ = tx.send(crate::dialog::ask(&q));
    });
    shown.is_ok() && rx.recv().unwrap_or(false)
}
