//! The menu's few words, in the languages the page speaks.

pub struct Words {
    pub open: &'static str,
    pub scan_now: &'static str,
    pub copy_command: &'static str,
    pub quit: &'static str,
    pub contact: &'static str,
    pub scanning: &'static str,
    pub no_scan: &'static str,
    safe: [&'static str; 3],
    scanned: [&'static str; 4],
    pub remove: &'static str,
    pub stop: &'static str,
    pub cancel: &'static str,
    ask_remove: [&'static str; 2],
    ask_stop: [&'static str; 2],
    checked: &'static str,
    checked_trash: &'static str,
    kept: [&'static str; 2],
    pub restore: &'static str,
    ask_restore: [&'static str; 2],
    pub restore_note: &'static str,
    pub removed_on: &'static str,
    pub branch: &'static str,
    pub in_part: &'static str,
    pub ask_rules: &'static str,
    pub rules_note: &'static str,
    pub rule_looser: &'static str,
    pub change: &'static str,
    pub from_to: &'static str,
    /// Days, hours, MB.
    units: [&'static str; 3],
    rules: [(&'static str, &'static str); 9],
}

const EN: Words = Words {
    open: "Open sparekit",
    scan_now: "Scan Now",
    copy_command: "Copy the Claude Code Command",
    quit: "Quit sparekit",
    contact: "Contact Support…",
    scanning: "Scanning…",
    no_scan: "No scan yet",
    safe: ["Nothing to remove safely", "1 item is safe to remove: {size}", "{n} items are safe to remove: {size}"],
    scanned: ["Scanned just now", "Scanned {n} min ago", "Scanned {n} h ago", "Scanned {n} days ago"],
    remove: "Remove",
    stop: "Stop",
    cancel: "Cancel",
    ask_remove: ["Remove 1 item ({size})?", "Remove {n} items ({size})?"],
    ask_stop: ["Stop 1 process ({size} of memory)?", "Stop {n} processes ({size} of memory)?"],
    checked: "Checked again just now. This is what goes and what it costs:",
    checked_trash: "Checked again just now. What goes to the Trash frees its space when you empty it. This is what goes and what it costs:",
    kept: ["1 more changed since the scan, and stays.", "{n} more changed since the scan, and stay."],
    restore: "Bring Back",
    ask_restore: ["Bring back 1 item?", "Bring back {n} items?"],
    restore_note: "Checked again just now. A worktree comes back at its commit, with the files that were copied out of it. Build folders don't come back: they are built again. What went to the Trash moves back to its place.",
    removed_on: "removed",
    branch: "branch",
    in_part: "Comes back in part:",
    ask_rules: "Change the rules sparekit decides by?",
    rules_note: "This change lets sparekit offer more for removal than it does now. Nothing is removed by it.",
    rule_looser: "Offers more than now.",
    change: "Change",
    from_to: "from {a} to {b} {unit}",
    units: ["days", "hours", "MB"],
    rules: [
        ("recent_days", "Kept after its last change: worktrees without a session record, scratch folders"),
        ("device_days", "Kept after its last use: simulators, their runtimes, Android emulators"),
        ("tool_days", "Kept after its last use: DerivedData, device support, tool versions"),
        ("worktree_build_days", "Quiet time before the build folders inside a worktree are offered"),
        ("build_stale_days", "Quiet time before a repo's build folders are offered"),
        ("model_idle_days", "A downloaded AI model is kept after it was downloaded or last read"),
        ("min_process_hours", "How long a forgotten process must have run"),
        ("save_limit_mb", "The most local files that are copied out of a worktree; above it the worktree is kept"),
        ("min_build_mb", "The smallest build folder, AI model or scratch folder that is listed"),
    ],
};

const HE: Words = Words {
    open: "פתח את sparekit",
    scan_now: "סרוק עכשיו",
    copy_command: "העתק את הפקודה ל-Claude Code",
    quit: "סגור את sparekit",
    contact: "פנייה לתמיכה…",
    scanning: "סורק…",
    no_scan: "עוד לא הייתה סריקה",
    safe: ["אין מה להסיר בבטחה", "אפשר להסיר בבטחה פריט אחד: {size}", "אפשר להסיר בבטחה {n} פריטים: {size}"],
    scanned: ["נסרק עכשיו", "נסרק לפני {n} דק׳", "נסרק לפני {n} שע׳", "נסרק לפני {n} ימים"],
    remove: "הסר",
    stop: "עצור",
    cancel: "ביטול",
    ask_remove: ["להסיר פריט אחד ({size})?", "להסיר {n} פריטים ({size})?"],
    ask_stop: ["לעצור תהליך אחד ({size} זיכרון)?", "לעצור {n} תהליכים ({size} זיכרון)?"],
    checked: "נבדק שוב עכשיו. זה מה שיוסר ומה זה עולה:",
    checked_trash: "נבדק שוב עכשיו. מה שעובר לפח מפנה מקום רק כשמרוקנים אותו. זה מה שיוסר ומה זה עולה:",
    kept: ["עוד פריט אחד השתנה מאז הסריקה, ונשאר.", "עוד {n} פריטים השתנו מאז הסריקה, ונשארים."],
    restore: "החזר",
    ask_restore: ["להחזיר פריט אחד?", "להחזיר {n} פריטים?"],
    restore_note: "נבדק שוב עכשיו. worktree חוזר לקומיט שלו, עם הקבצים שהועתקו ממנו לפני ההסרה. תיקיות בנייה לא חוזרות: בונים אותן מחדש. מה שעבר לפח חוזר למקומו.",
    removed_on: "הוסר",
    branch: "ענף",
    in_part: "חוזר רק בחלקו:",
    ask_rules: "לשנות את הכללים ש-sparekit מחליט לפיהם?",
    rules_note: "אחרי השינוי sparekit יציע להסיר יותר ממה שהוא מציע עכשיו. השינוי עצמו לא מסיר שום דבר.",
    rule_looser: "מציע יותר מעכשיו.",
    change: "שנה",
    from_to: "מ-{a} ל-{b} {unit}",
    units: ["ימים", "שעות", "MB"],
    rules: [
        ("recent_days", "כמה זמן נשמרים אחרי השינוי האחרון: worktrees בלי רישום של סשן ותיקיות זמניות"),
        ("device_days", "כמה זמן נשמרים אחרי השימוש האחרון: סימולטורים, ה-runtimes שלהם ואמולטורים של Android"),
        ("tool_days", "כמה זמן נשמרים אחרי השימוש האחרון: DerivedData, קבצי מכשירים וגרסאות של כלים"),
        ("worktree_build_days", "כמה זמן של שקט לפני שמוצעות תיקיות הבנייה שבתוך worktree"),
        ("build_stale_days", "כמה זמן של שקט לפני שמוצעות תיקיות הבנייה של ריפו"),
        ("model_idle_days", "כמה זמן נשמר מודל AI אחרי ההורדה או הקריאה האחרונה"),
        ("min_process_hours", "כמה זמן תהליך שנשכח צריך לרוץ"),
        ("save_limit_mb", "כמה קבצים מקומיים מועתקים לכל היותר מ-worktree. מעל זה הוא נשמר"),
        ("min_build_mb", "תיקיית הבנייה, המודל או התיקייה הזמנית הקטנים ביותר שמוצגים"),
    ],
};

/// Hebrew for a Hebrew system, English for any other.
pub fn for_locale(locale: Option<&str>) -> &'static Words {
    match locale {
        Some(l) if l.starts_with("he") || l.starts_with("iw") => &HE,
        _ => &EN,
    }
}

/// The language of the page the request came from.
pub fn in_hebrew(yes: bool) -> &'static Words {
    if yes { &HE } else { &EN }
}

impl Words {
    pub fn rule(&self, key: &str) -> &'static str {
        self.rules.iter().find(|r| r.0 == key).map(|r| r.1).unwrap_or("?")
    }

    pub fn unit(&self, unit: &str) -> &'static str {
        self.units[match unit { "days" => 0, "hours" => 1, _ => 2 }]
    }

    pub fn ask(&self, stop: bool, count: usize, size: &str) -> String {
        let form = if stop { self.ask_stop } else { self.ask_remove };
        form[(count > 1) as usize].replace("{n}", &count.to_string()).replace("{size}", &format!("\u{2066}{size}\u{2069}"))
    }

    pub fn ask_restore(&self, count: usize) -> String {
        self.ask_restore[(count > 1) as usize].replace("{n}", &count.to_string())
    }

    pub fn checked(&self, trash: bool, kept: usize) -> String {
        let s = if trash { self.checked_trash } else { self.checked };
        match kept {
            0 => s.to_string(),
            n => format!("{} {s}", self.kept[(n > 1) as usize].replace("{n}", &n.to_string())),
        }
    }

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
