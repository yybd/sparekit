//! The menu's few words, in the languages the page speaks.

pub struct Words {
    pub open: &'static str,
    pub scan_now: &'static str,
    pub copy_command: &'static str,
    pub quit: &'static str,
    pub scanning: &'static str,
    pub no_scan: &'static str,
    safe: [&'static str; 3],
    scanned: [&'static str; 4],
}

const EN: Words = Words {
    open: "Open sparekit",
    scan_now: "Scan Now",
    copy_command: "Copy the Claude Code Command",
    quit: "Quit sparekit",
    scanning: "Scanning…",
    no_scan: "No scan yet",
    safe: ["Nothing to remove safely", "1 item is safe to remove: {size}", "{n} items are safe to remove: {size}"],
    scanned: ["Scanned just now", "Scanned {n} min ago", "Scanned {n} h ago", "Scanned {n} days ago"],
};

const HE: Words = Words {
    open: "פתח את sparekit",
    scan_now: "סרוק עכשיו",
    copy_command: "העתק את הפקודה ל-Claude Code",
    quit: "סגור את sparekit",
    scanning: "סורק…",
    no_scan: "עוד לא הייתה סריקה",
    safe: ["אין מה להסיר בבטחה", "אפשר להסיר בבטחה פריט אחד: {size}", "אפשר להסיר בבטחה {n} פריטים: {size}"],
    scanned: ["נסרק עכשיו", "נסרק לפני {n} דק׳", "נסרק לפני {n} שע׳", "נסרק לפני {n} ימים"],
};

/// Hebrew for a Hebrew system, English for any other.
pub fn for_locale(locale: Option<&str>) -> &'static Words {
    match locale {
        Some(l) if l.starts_with("he") || l.starts_with("iw") => &HE,
        _ => &EN,
    }
}

impl Words {
    pub fn safe(&self, count: usize, size: &str) -> String {
        self.safe[count.min(2)]
            .replace("{n}", &count.to_string())
            // Kept left to right inside a Hebrew line.
            .replace("{size}", &format!("\u{2066}{size}\u{2069}"))
    }

    pub fn scanned(&self, secs: u64) -> String {
        let (i, n) = match secs {
            0..60 => (0, 0),
            60..3600 => (1, secs / 60),
            3600..172_800 => (2, secs / 3600),
            _ => (3, secs / 86_400),
        };
        self.scanned[i].replace("{n}", &n.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_language_and_counts() {
        assert_eq!(for_locale(Some("he-IL")).scan_now, HE.scan_now);
        assert_eq!(for_locale(None).scan_now, EN.scan_now);
        assert_eq!(EN.safe(0, "0 B"), "Nothing to remove safely");
        assert!(EN.safe(12, "3.0 GB").starts_with("12 items"));
        assert_eq!(EN.scanned(59), "Scanned just now");
        assert_eq!(EN.scanned(125), "Scanned 2 min ago");
        assert_eq!(EN.scanned(7200), "Scanned 2 h ago");
        assert_eq!(EN.scanned(3 * 86_400), "Scanned 3 days ago");
    }
}
