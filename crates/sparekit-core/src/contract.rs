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
    let codes = crate::provider::kinds().flat_map(|k| k.loses.iter().map(|c| format!("f_{c}")));
    let mut m = missing(codes);
    // A build folder comes back by its own name's words (`cb_target`), under `cb_build`.
    let back = crate::provider::kinds().flat_map(|k| k.comes_back.iter()).map(|c| if *c == "cb_build" { c.to_string() } else { format!("f_{c}") });
    m.extend(missing(back));
    assert!(m.is_empty(), "{m:?}");
    for k in crate::provider::kinds() {
        assert!(k.action == crate::provider::Action::Worktree || !k.loses.is_empty() && !k.comes_back.is_empty(), "{} says nothing of what it loses", k.id);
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
