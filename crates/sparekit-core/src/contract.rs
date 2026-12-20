//! The contract every provider, holder and interface is held to, checked from their
//! declarations: what one declares is said in every language, and the words this project
//! retired don't come back. Each provider's own tests run it on fixtures of its own; the
//! evidence set stops a test build on a fact its provider didn't declare.

use crate::provider::every;
use std::collections::BTreeSet;
use std::path::Path;

fn missing(keys: impl IntoIterator<Item = String>) -> Vec<String> {
    let keys: BTreeSet<String> = keys.into_iter().collect();
    let mut out = Vec::new();
    for w in crate::words::all() {
        for k in &keys {
            if !w.page.contains_key(k) {
                out.push(format!("{}: {k}", w.lang));
            }
        }
    }
    out
}

/// Every fact a provider declares or words, and the core's own, in all ten languages.
#[test]
fn every_declared_fact_is_said_in_every_language() {
    let codes = every()
        .flat_map(|p| p.words.iter().map(|w| &w.0))
        .chain(crate::checks::ALL.iter().flat_map(|c| c.finds.iter().map(|(code, _)| code)))
        .map(|c| format!("f_{c}"));
    let m = missing(codes);
    assert!(m.is_empty(), "{m:?}");
}

/// What every kind may say it loses and how it comes back, in all ten languages.
#[test]
fn every_kind_has_its_words() {
    let codes = crate::provider::kinds().flat_map(|k| k.loses.iter().chain(k.gone).map(|c| format!("f_{c}")));
    let mut m = missing(codes);
    // A build folder comes back by its own name's words (`cb_target`), under `cb_build`.
    let back = crate::provider::kinds().flat_map(|k| k.comes_back.iter()).map(|c| if *c == "cb_build" { c.to_string() } else { format!("f_{c}") });
    m.extend(missing(back));
    assert!(m.is_empty(), "{m:?}");
    for k in crate::provider::kinds() {
        assert!(k.action == crate::provider::Action::Worktree || !k.loses.is_empty() && !k.comes_back.is_empty(), "{} says nothing of what it loses", k.id);
        assert!(!k.gone.is_empty(), "{} says nothing of what can't come back", k.id);
        for g in k.gone {
            assert!(g.starts_with("gone_") && !crate::items::fact_en(&crate::model::Fact::new(g, &[])).starts_with("gone_"), "{}: {g}", k.id);
        }
    }
}

/// Every check a kind chooses is one there is, of a kind's.
#[test]
fn every_kind_chooses_checks_there_are() {
    for k in crate::provider::kinds() {
        for id in k.checks {
            assert!(crate::checks::by_id(id).is_some_and(|c| c.applies == crate::checks::Applies::Chosen), "{}: {id}", k.id);
        }
    }
}

/// Every kind, in all ten languages.
#[test]
fn every_kind_is_named_in_every_language() {
    let m = missing(crate::provider::kinds().map(|k| format!("kind_{}", k.id)));
    assert!(m.is_empty(), "{m:?}");
}

/// Every question of every action, in all ten languages.
#[test]
fn every_question_is_said_in_every_language() {
    let qs = crate::provider::kinds().flat_map(|k| k.questions()).map(|q| format!("ev_q_{q}"));
    let m = missing(qs);
    assert!(m.is_empty(), "{m:?}");
}

fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs" || x == "html") {
                out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    out
}

/// What every provider looked at, in all ten languages.
#[test]
fn every_source_is_said_in_every_language() {
    // Every `"s_…"` in the code: a source's code is often passed on before `Source::new`.
    let mut codes = BTreeSet::new();
    for (path, text) in sources().iter().filter(|(p, _)| p.ends_with(".rs") && !p.ends_with("contract.rs")) {
        for part in text.split("\"s_").skip(1) {
            let code = &part[..part.find('"').unwrap_or(0)];
            if !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()) {
                codes.insert(format!("s_{code}"));
            } else {
                assert!(!code.is_empty() || part.starts_with('"'), "{path}: s_{code}");
            }
        }
    }
    assert!(codes.len() > 10, "{codes:?}");
    let m = missing(codes);
    assert!(m.is_empty(), "{m:?}");
}

/// The words architecture.md retired, and the names of what was renamed, stay gone from the
/// code and the documents.
#[test]
fn the_words_retired_dont_come_back() {
    const RETIRED: &[&str] =
        &["agents::", "`agents/`", "src/agents", "link.rs", "BUILT_IN", "Action::floor", "DeviceScope", "CacheScope", "AiScope", "adapter"];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut texts = sources();
    for d in ["docs", "."] {
        for e in std::fs::read_dir(root.join(d)).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "md") {
                texts.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let mut found = Vec::new();
    for (path, text) in &texts {
        if path.ends_with("contract.rs") {
            continue;
        }
        // The table of words names what each one is not.
        for line in text.lines().filter(|l| !l.starts_with("| **")) {
            for w in RETIRED {
                if line.contains(w) {
                    found.push(format!("{path}: {w}"));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// A holder says what is, never what may go: nothing in `holders/` makes a holding or names
/// one of the codes a check finds.
#[test]
fn no_holder_finds_a_holding() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/holders");
    let codes: Vec<&str> = crate::checks::ALL.iter().flat_map(|c| c.finds.iter().map(|f| f.0)).collect();
    let mut found = vec![];
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        let name = e.file_name().to_string_lossy().into_owned();
        if text.contains("Fact") {
            found.push(format!("{name} makes a holding"));
        }
        found.extend(codes.iter().filter(|c| text.contains(&format!("\"{c}\""))).map(|c| format!("{name} names {c}")));
    }
    assert!(codes.len() > 50, "the checks' codes weren't read");
    assert!(found.is_empty(), "{found:#?}");
}

/// What a holder's states hold is decided in one place: `records`, which `hosts` fills.
/// `holders::shown` reads them too, to name who is in a folder: shown, never decided by.
#[test]
fn one_check_reads_every_holders_states() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let reads = ["hosts.leases", "h.leases", "hosts.threads", "h.threads", "hosts.sessions", "h.sessions", ".open_unread", "hosts.open", "h.open"];
    let mut found = vec![];
    let mut files: Vec<std::path::PathBuf> = vec![];
    for d in [src.clone(), src.join("holders"), src.join("interfaces"), src.join("platform")] {
        files.extend(std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "rs")));
    }
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
        if ["hosts.rs", "records.rs", "holders/shown.rs", "contract.rs"].contains(&rel.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        // A test may look at what was read.
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        found.extend(reads.iter().filter(|r| code.contains(*r)).map(|r| format!("{rel} reads {r}")));
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// Every word of what the records hold takes the holder's name, and names no holder: a new
/// holder adds no words.
#[test]
fn a_new_holder_adds_no_words() {
    let codes: Vec<&str> = ["tree_sessions", "tree_desktop", "tree_chat", "temp_session"]
        .iter()
        .flat_map(|id| crate::checks::by_id(id).unwrap().finds.iter().map(|f| f.0))
        .chain(["session_no_record", "session_busy", "session_recent", "session_elsewhere", "session_unsaved", "tree_proc_claude"])
        .collect();
    let names: Vec<&str> = crate::holders::ALL.iter().map(|h| h.name).chain(["Claude", "Codex", "Cursor", "Antigravity"]).collect();
    for lang in crate::words::all() {
        let words: Vec<(String, String)> = codes
            .iter()
            .map(|c| format!("f_{c}"))
            .chain(["ev_q_sessions", "ev_q_desktop", "ev_q_chat"].map(String::from))
            .filter_map(|k| Some((k.clone(), lang.page.get(&k)?.to_string())))
            .collect();
        assert!(words.len() > 15, "{}: the words weren't read", lang.lang);
        for (k, w) in words {
            assert!(!names.iter().any(|n| w.contains(n)), "{} {k} names a holder: {w}", lang.lang);
        }
    }
}

/// The fields a struct of `model.rs` serializes: every `pub` field but those skipped and
/// those flattened into it.
fn fields(src: &str, name: &str) -> Vec<String> {
    let from = src.find(&format!("pub struct {name} {{")).unwrap_or_else(|| panic!("no struct {name}"));
    let body = &src[from..from + src[from..].find("\n}\n").unwrap()];
    let mut out = vec![];
    let mut skip = false;
    for l in body.lines().map(str::trim) {
        if l.starts_with("#[serde(") {
            skip |= l.contains("skip)") || l.contains("skip,") || l.contains("flatten");
            continue;
        }
        if let Some(f) = l.strip_prefix("pub ").and_then(|r| r.split_once(':')).map(|(f, _)| f) {
            if !skip && !f.contains(' ') {
                out.push(f.to_string());
            }
            skip = false;
        }
    }
    out
}

/// What the report holds is written in interface.md: a field added without its line there
/// fails, so no interface reads a field nobody described.
#[test]
fn every_field_of_the_report_is_named() {
    let src = include_str!("model.rs");
    let doc = include_str!("../../../docs/interface.md");
    let section = &doc[doc.find("## The report").unwrap()..doc.find("## The look").unwrap()];
    for (strukt, min) in [("ScanReport", 20), ("Resource", 25)] {
        let all = fields(src, strukt);
        assert!(all.len() >= min, "{strukt}: {all:?}");
        let missing: Vec<&String> = all.iter().filter(|f| !section.contains(&format!("`{f}`"))).collect();
        assert!(missing.is_empty(), "fields of {strukt} not in interface.md's report: {missing:?}");
    }
    assert!(section.contains("`type`"), "a holding's type");
}
