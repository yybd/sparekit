//! The window's own way of asking: an alert of the app, on its main thread.
//!
//! The page asks the local server (`sparekit_core::web`), which checks the ids again and
//! comes here with the question. Only the user's answer in this alert removes anything.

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
