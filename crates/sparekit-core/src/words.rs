//! The words of the program, in every language it speaks. One file for each in `lang/`:
//! `page` is what the page says, and `app` what the menu, the dialogs and a mail say.
//!
//! Adding a language: copy `lang/en.json`, translate it, and add it to `LANGS`, to the page's
//! list of languages and, if it is written right to left, to `rtl`. The tests say what is missing.

use crate::model::Fact;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const LANGS: &[(&str, &str)] = &[
    ("en", include_str!("lang/en.json")),
    ("es", include_str!("lang/es.json")),
    ("fr", include_str!("lang/fr.json")),
    ("de", include_str!("lang/de.json")),
    ("pt", include_str!("lang/pt.json")),
    ("ru", include_str!("lang/ru.json")),
    ("zh", include_str!("lang/zh.json")),
    ("ja", include_str!("lang/ja.json")),
    ("ar", include_str!("lang/ar.json")),
    ("he", include_str!("lang/he.json")),
];

pub struct Words {
    pub lang: &'static str,
    pub rtl: bool,
    pub app: App,
    pub page: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct File {
    app: App,
    page: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub open: String,
    pub scan_now: String,
    pub copy_command: String,
    pub quit: String,
    pub contact: String,
    pub scanning: String,
    pub no_scan: String,
    pub safe: [String; 3],
    pub scanned: [String; 4],
    pub remove: String,
    pub stop: String,
    pub cancel: String,
    pub ask_remove: [String; 2],
    pub ask_stop: [String; 2],
    pub ask_stop_session: [String; 2],
    pub g_now: String,
    pub g_trash: String,
    pub g_trash_note: String,
    pub g_held: String,
    pub g_held_note: String,
    pub g_worktrees: String,
    pub l_where: String,
    pub l_quiet: String,
    pub l_closing: String,
    /// Before the processes a stop ends.
    pub l_ends: String,
    pub l_lost: String,
    pub l_stays: String,
    pub l_back: String,
    pub l_resume: String,
    pub l_copied: String,
    pub l_rebuild: String,
    /// Before what can't come back.
    pub l_gone: String,
    /// Before the build folders that go with a worktree.
    pub l_with: String,
    pub l_removed: String,
    pub l_branch: String,
    pub l_part: String,
    pub closing: String,
    pub copied_first: String,
    pub branch_stays: String,
    pub commits_stay: String,
    pub rebuild: String,
    /// What goes and what stays, for a loss the page says in one sentence.
    pub halves: BTreeMap<String, [String; 2]>,
    pub checked: String,
    pub kept: [String; 2],
    pub restore: String,
    pub ask_restore: [String; 2],
    pub restore_note: String,
    pub restore_note_held: String,
    pub ask_rules: String,
    pub rules_note: String,
    pub rule_looser: String,
    pub kind_on: String,
    pub rule_sooner: String,
    pub rules_note_held: String,
    pub change: String,
    pub from_to: String,
    pub ask_support: String,
    pub ask_feedback: String,
    pub more: String,
}

/// The words of one language are the same words.
impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        self.lang == other.lang
    }
}

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.lang)
    }
}

static WORDS: LazyLock<Vec<Words>> = LazyLock::new(|| {
    LANGS
        .iter()
        .map(|(lang, text)| {
            // Checked by the tests: a file that doesn't read never ships.
            let f: File = serde_json::from_str(text).unwrap_or_else(|e| panic!("lang/{lang}.json: {e}"));
            Words { lang, rtl: matches!(*lang, "he" | "ar"), app: f.app, page: f.page }
        })
        .collect()
});

/// The page's texts, as the page reads them.
pub fn for_page() -> &'static str {
    static JSON: LazyLock<String> = LazyLock::new(|| {
        let all: BTreeMap<_, _> = WORDS.iter().map(|w| (w.lang, &w.page)).collect();
        // Inside a <script>, `</` would end it.
        serde_json::to_string(&all).unwrap_or_default().replace("</", "<\\/")
    });
    &JSON
}

pub fn all() -> &'static [Words] {
    &WORDS
}

/// The words of a system's locale (`pt-BR`, `he_IL`) or of a page's language. English for
/// any other.
pub fn for_locale(locale: Option<&str>) -> &'static Words {
    let want = locale.and_then(|l| l.get(..2)).map(|l| if l == "iw" { "he" } else { l });
    WORDS.iter().find(|w| Some(w.lang) == want).unwrap_or(&WORDS[0])
}

/// Kept left to right inside a right-to-left line.
pub fn ltr(s: &str) -> String {
    format!("\u{2066}{s}\u{2069}")
}

/// "file(s)" is one file after a 1, and files after any other number.
fn one_or_many(s: &str) -> String {
    let mut out = s.to_string();
    for mark in ["(es)", "(s)"] {
        while let Some(at) = out.find(mark) {
            let before = out[..at].trim_end_matches(|c: char| !c.is_ascii_digit());
            let digits = before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            let one = &before[before.len() - digits..] == "1";
            out.replace_range(at..at + mark.len(), if one { "" } else { &mark[1..mark.len() - 1] });
        }
    }
    out
}

impl Words {
    /// A text of the page, for a dialog: the same words for the same thing. Filled in, and
    /// without the page's marks for code and emphasis.
    pub fn page(&self, key: &str, args: &BTreeMap<String, String>) -> Option<String> {
        let mut s = self.page.get(key)?.as_str()?.replace(['`', '*'], "");
        for (k, v) in args {
            let v = if v.chars().all(|c| c.is_ascii_digit()) { v.clone() } else { ltr(v) };
            s = s.replace(&format!("{{{k}}}"), &v);
        }
        Some(one_or_many(&s))
    }

    pub fn fact(&self, f: &Fact) -> String {
        self.page(&format!("f_{}", f.code), &f.args).unwrap_or_else(|| crate::items::fact_en(f))
    }

    pub fn rule(&self, key: &str) -> String {
        self.page(&format!("rl_{key}"), &BTreeMap::new()).unwrap_or_else(|| key.into())
    }

    pub fn kind(&self, id: &str) -> String {
        self.page(&format!("kind_{id}"), &BTreeMap::new()).unwrap_or_else(|| id.into())
    }

    pub fn unit(&self, unit: &str) -> String {
        self.page(&format!("y_unit_{unit}"), &BTreeMap::new()).unwrap_or_else(|| unit.into())
    }

    pub fn ask(&self, stop: bool, sessions: bool, count: usize, size: &str) -> String {
        let form = match (stop, sessions) {
            (true, true) => &self.app.ask_stop_session,
            (true, false) => &self.app.ask_stop,
            _ => &self.app.ask_remove,
        };
        form[(count > 1) as usize].replace("{n}", &count.to_string()).replace("{size}", &format!("\u{2066}{size}\u{2069}"))
    }

    pub fn ask_restore(&self, count: usize) -> String {
        self.app.ask_restore[(count > 1) as usize].replace("{n}", &count.to_string())
    }

    pub fn checked(&self, kept: usize) -> String {
        let s = &self.app.checked;
        match kept {
            0 => s.to_string(),
            n => format!("{s} {}", self.app.kept[(n > 1) as usize].replace("{n}", &n.to_string())),
        }
    }

    pub fn safe(&self, count: usize, size: &str) -> String {
        self.app.safe[count.min(2)]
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
        self.app.scanned[i].replace("{n}", &n.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn picks_a_language_and_counts() {
        assert_eq!(for_locale(Some("he-IL")).lang, "he");
        assert_eq!(for_locale(Some("pt_BR")).lang, "pt");
        assert_eq!(for_locale(Some("xx")).lang, "en");
        let en = for_locale(None);
        assert_eq!(en.lang, "en");
        assert_eq!(en.safe(0, "0 B"), "Nothing to remove safely");
        assert!(en.safe(12, "3.0 GB").starts_with("12 items"));
        assert_eq!(en.scanned(59), "Scanned just now");
        assert_eq!(en.scanned(125), "Scanned 2 min ago");
        assert_eq!(en.scanned(7200), "Scanned 2 h ago");
        assert_eq!(en.scanned(3 * 86_400), "Scanned 3 days ago");
        assert_eq!(one_or_many("1 file(s) of 3 box(es)"), "1 file of 3 boxes");
    }

    fn marks(v: &serde_json::Value) -> BTreeSet<String> {
        let s = v.to_string();
        s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|x| x.0.to_string())).filter(|p| p.chars().all(|c| c.is_alphanumeric() || c == '_')).collect()
    }
    fn codes(v: &serde_json::Value) -> usize {
        v.to_string().matches('`').count()
    }

    /// Every language says everything English does: the same texts, with the same values and
    /// commands in them, and as many lines in each list.
    #[test]
    fn every_language_has_every_text() {
        let file = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
        let en = file(LANGS[0].1);
        for (lang, text) in LANGS {
            let other = file(text);
            for part in ["app", "page"] {
                let (a, b) = (en[part].as_object().unwrap(), other[part].as_object().unwrap());
                let keys = |m: &serde_json::Map<String, serde_json::Value>| m.keys().cloned().collect::<BTreeSet<_>>();
                assert_eq!(keys(a).symmetric_difference(&keys(b)).collect::<Vec<_>>(), Vec::<&String>::new(), "{lang}");
                for (k, v) in a {
                    let o = &b[k];
                    assert_eq!(marks(v), marks(o), "{lang}: the values in {k}");
                    assert_eq!(v.as_array().map(Vec::len), o.as_array().map(Vec::len), "{lang}: {k}");
                    assert_eq!(codes(o) % 2, 0, "{lang}: an open ` in {k}");
                    let empty = |v: &serde_json::Value| v.as_array().cloned().unwrap_or(vec![v.clone()]).iter().any(|x| x == "");
                    assert_eq!(empty(v), empty(o), "{lang}: {k} is empty");
                }
            }
        }
    }
}
