//! The question before anything goes: a native window with what was asked, what happens to
//! each thing and what is lost with it. The page can't reach it, so it can't answer it.

use sparekit_core::ask::Question;

/// True only when the user pressed the button that does it. Return does nothing, and Escape
/// cancels.
#[cfg(not(target_os = "macos"))]
pub fn ask(_: &Question) -> bool {
    false
}

#[cfg(target_os = "macos")]
pub use mac::ask;

#[cfg(target_os = "macos")]
mod mac {
    use super::Question;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{define_class, msg_send, sel, AnyThread, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::*;
    use objc2_foundation::*;

    const WIDTH: f64 = 560.0;
    const SIDE: f64 = 28.0;
    const YES: NSModalResponse = 1;
    const NO: NSModalResponse = 0;

    define_class!(
        // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct Answer;

        impl Answer {
            #[unsafe(method(yes:))]
            fn yes(&self, _: Option<&AnyObject>) {
                NSApplication::sharedApplication(self.mtm()).stopModalWithCode(YES);
            }
            #[unsafe(method(no:))]
            fn no(&self, _: Option<&AnyObject>) {
                NSApplication::sharedApplication(self.mtm()).stopModalWithCode(NO);
            }
        }
    );

    pub fn ask(q: &Question) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        // SAFETY: a plain `init` of a class with no state.
        let answer: Retained<Answer> = unsafe { msg_send![Answer::alloc(mtm), init] };
        let window = window(q, &answer, mtm);
        let app = NSApplication::sharedApplication(mtm);
        app.activate();
        let said = app.runModalForWindow(&window);
        window.orderOut(None);
        said == YES
    }

    /// Laid out from the bottom up, as AppKit counts.
    fn window(q: &Question, answer: &Answer, mtm: MainThreadMarker) -> Retained<NSWindow> {
        let inner = WIDTH - 2.0 * SIDE;
        let title = label(&q.title, NSFont::boldSystemFontOfSize(20.0), &NSColor::labelColor(), q.rtl, mtm);
        let note = label(&q.note, NSFont::systemFontOfSize(12.5), &NSColor::secondaryLabelColor(), q.rtl, mtm);
        let tall = |l: &NSTextField| l.sizeThatFits(NSSize::new(inner, 1000.0)).height.ceil();
        let (title_h, note_h) = (tall(&title), tall(&note));

        let scroll = NSTextView::scrollableTextView(mtm);
        let text = scroll.documentView().and_then(|v| v.downcast::<NSTextView>().ok());
        let mut list_h = 80.0;
        if let Some(text) = &text {
            text.setEditable(false);
            text.setDrawsBackground(false);
            text.setTextContainerInset(NSSize::new(0.0, 14.0));
            scroll.setFrame(rect(0.0, 0.0, WIDTH, 100.0));
            text.setFrame(rect(0.0, 0.0, WIDTH, 100.0));
            // SAFETY: both are read and used on the main thread only, as here.
            unsafe {
                if let Some(c) = text.textContainer() {
                    // A label stands two points in from its frame.
                    c.setLineFragmentPadding(SIDE + 2.0);
                }
                if let Some(store) = text.textStorage() {
                    store.setAttributedString(&list(q));
                }
                if let (Some(c), Some(l)) = (text.textContainer(), text.layoutManager()) {
                    l.ensureLayoutForTextContainer(&c);
                    list_h = (l.usedRectForTextContainer(&c).size.height + 28.0).ceil().clamp(80.0, 440.0);
                }
            }
        }
        scroll.setDrawsBackground(false);
        scroll.setBorderType(NSBorderType::NoBorder);

        let foot = 64.0;
        let height = foot + list_h + 18.0 + note_h + 6.0 + title_h + 22.0;
        // SAFETY: made on the main thread, and closed only by dropping it.
        let window = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, WIDTH, height),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        window.setTitle(&NSString::from_str("sparekit"));
        let Some(view) = window.contentView() else { return window };

        title.setFrame(rect(SIDE, height - 22.0 - title_h, inner, title_h));
        note.setFrame(rect(SIDE, height - 22.0 - title_h - 6.0 - note_h, inner, note_h));
        scroll.setFrame(rect(0.0, foot, WIDTH, list_h));
        for v in [&title, &note] {
            view.addSubview(v);
        }
        view.addSubview(&scroll);
        for y in [foot, foot + list_h] {
            let line = NSBox::new(mtm);
            line.setBoxType(NSBoxType::Separator);
            line.setFrame(rect(0.0, y, WIDTH, 1.0));
            view.addSubview(&line);
        }

        let button = |text: &str, action, key: &str| {
            // SAFETY: `Answer` has both actions, and lives until the window is gone.
            let b = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(text), Some(answer), Some(action), mtm) };
            b.setControlSize(NSControlSize::Large);
            b.setKeyEquivalent(&NSString::from_str(key));
            b.sizeToFit();
            b
        };
        let yes = button(q.yes, sel!(yes:), "");
        let color = if q.danger { NSColor::systemRedColor() } else { NSColor::controlAccentColor() };
        yes.setBezelColor(Some(&color));
        yes.setHasDestructiveAction(q.danger);
        let no = button(q.no, sel!(no:), "\u{1b}");
        // The one that does it is the last on the line, whichever way the language reads.
        let mut at = SIDE;
        for b in [&yes, &no] {
            let size = NSSize::new(b.frame().size.width.max(96.0), b.frame().size.height);
            let x = if q.rtl { at } else { WIDTH - at - size.width };
            b.setFrame(NSRect::new(NSPoint::new(x, ((foot - size.height) / 2.0).round()), size));
            view.addSubview(b);
            at += size.width + 10.0;
        }
        window.setInitialFirstResponder(Some(&no));
        window.center();
        window
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
    }

    fn label(s: &str, font: Retained<NSFont>, color: &NSColor, rtl: bool, mtm: MainThreadMarker) -> Retained<NSTextField> {
        let l = NSTextField::wrappingLabelWithString(&NSString::from_str(s), mtm);
        l.setFont(Some(&font));
        l.setTextColor(Some(color));
        l.setSelectable(false);
        if rtl {
            l.setBaseWritingDirection(NSWritingDirection::RightToLeft);
            l.setAlignment(NSTextAlignment::Right);
        }
        l
    }

    /// Groups, their things and what is said of each, as one text: it scrolls, reads aloud and
    /// can be copied, however long it is.
    fn list(q: &Question) -> Retained<NSMutableAttributedString> {
        let out = NSMutableAttributedString::new();
        let size = |n: f64| NSFont::systemFontOfSize(n);
        let put = |text: &str, font: Retained<NSFont>, color: Retained<NSColor>, before: f64, tab: bool| {
            let style = NSMutableParagraphStyle::new();
            let dir = if q.rtl { NSWritingDirection::RightToLeft } else { NSWritingDirection::LeftToRight };
            style.setBaseWritingDirection(dir);
            style.setAlignment(if q.rtl { NSTextAlignment::Right } else { NSTextAlignment::Left });
            style.setParagraphSpacingBefore(if out.length() == 0 { 0.0 } else { before });
            style.setLineSpacing(1.5);
            if tab {
                // The size stands at the far end of the line.
                let far = WIDTH - 2.0 * (SIDE + 2.0);
                let align = if q.rtl { NSTextAlignment::Left } else { NSTextAlignment::Right };
                // SAFETY: an empty dictionary is a valid set of options.
                let stop = unsafe { NSTextTab::initWithTextAlignment_location_options(NSTextTab::alloc(), align, far, &NSDictionary::new()) };
                style.setTabStops(Some(&NSArray::from_retained_slice(&[stop])));
                style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            }
            // SAFETY: each key is given the kind of value AppKit wants for it.
            let part = unsafe {
                let keys: [&NSString; 3] = [NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName];
                let values: [Retained<AnyObject>; 3] = [font.into(), color.into(), style.into()];
                let attrs = NSDictionary::from_retained_objects(&keys, &values);
                let text = if out.length() == 0 { text.to_string() } else { format!("\n{text}") };
                NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(&text), Some(&attrs))
            };
            out.appendAttributedString(&part);
        };
        let ink = |loss: bool| if loss { NSColor::systemRedColor() } else { NSColor::secondaryLabelColor() };
        for g in &q.groups {
            if !g.title.is_empty() {
                put(&g.title, NSFont::boldSystemFontOfSize(14.0), NSColor::labelColor(), 24.0, false);
            }
            for (n, l) in g.lines.iter().enumerate() {
                put(&l.text, size(12.0), ink(l.loss), if n == 0 && g.title.is_empty() { 24.0 } else { 3.0 }, false);
            }
            for r in &g.rows {
                let name = short(&r.name);
                let top = r.size.as_ref().map_or(name.clone(), |s| format!("{name}\t{s}"));
                // SAFETY: a constant of AppKit.
                let medium = unsafe { NSFontWeightMedium };
                put(&top, NSFont::systemFontOfSize_weight(13.0, medium), NSColor::labelColor(), 13.0, true);
                for l in &r.lines {
                    put(&l.text, size(12.0), ink(l.loss), 2.0, false);
                }
            }
        }
        out
    }

    /// A name that leaves room for the size on its line.
    fn short(s: &str) -> String {
        let s = s.replace(['\n', '\t'], " ");
        if s.chars().count() <= 56 {
            return s;
        }
        // A direction opened before the cut is closed after it.
        let end = if s.starts_with('\u{2066}') { "\u{2069}" } else { "" };
        format!("{}…{end}", s.chars().take(55).collect::<String>())
    }
}
