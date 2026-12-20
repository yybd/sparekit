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

// ---- The documentation form (adding.md, "Documenting a module") ----

/// A source file of this crate, by its path from the crate's folder.
fn source(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The code before its unit tests: what a test declares there is no module.
fn code(path: &str) -> String {
    let s = source(path);
    match s.find("\n#[cfg(test)]\nmod tests") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// The comment of one module: where it is, and its lines with the comment's mark taken off.
struct Doc {
    at: String,
    lines: Vec<String>,
}

/// The `//!` lines at the top of a file.
fn file_doc(path: &str) -> Doc {
    let lines = source(path).lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim().to_string()).collect();
    Doc { at: path.into(), lines }
}

/// The comment lines right above line `i` (`///` or `//`), past its attributes.
fn doc_above(path: &str, lines: &[&str], i: usize) -> Doc {
    let mut out = Vec::new();
    let mut j = i;
    while j > 0 {
        j -= 1;
        let l = lines[j].trim();
        if l.starts_with("#[") {
            continue;
        }
        let Some(text) = l.strip_prefix("///").or_else(|| l.strip_prefix("//")) else { break };
        out.push(text.trim().to_string());
    }
    out.reverse();
    Doc { at: format!("{path}:{}", i + 1), lines: out }
}

/// Each heading of its sort a comment has, and what it says, its following lines included.
/// Any other line is text: the heading before it goes on, or it comes before them all.
fn headings(d: &Doc, sort: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in &d.lines {
        match sort.iter().find(|h| l.strip_prefix(**h).is_some_and(|r| r.starts_with(':'))) {
            Some(h) => out.push((h.to_string(), l[h.len() + 1..].trim().to_string())),
            None => {
                if let Some(last) = out.last_mut() {
                    last.1.push(' ');
                    last.1.push_str(l);
                }
            }
        }
    }
    out
}

/// Every module, with the headings its sort asks for. Found from the code's own lists.
fn documented() -> Vec<(Doc, &'static [&'static str])> {
    const PROVIDER: &[&str] = &["Source", "Source absent", "Source unreadable", "Doesn't see", "Tested by"];
    const CHECK: &[&str] = &["Reads", "Applies to", "Finds", "Couldn't look", "Tested by"];
    const HOLDER: &[&str] = &["Program", "Records", "Not read", "Processes under a session", "Tested by"];
    const PLATFORM: &[&str] = &["System", "Facts it gives", "Methods it carries out", "Tested by"];
    const KIND: &[&str] = &["Found from", "The owner's word", "Tested by"];
    let mut out = Vec::new();
    let list = |path: &str, name: &str| -> Vec<String> {
        let s = code(path);
        let head = format!("pub const ALL: &[&{name}] = &[");
        let from = s.find(&head).unwrap_or_else(|| panic!("{name}::ALL in {path}")) + head.len();
        let body = &s[from..from + s[from..].find("];").unwrap()];
        body.split('&').map(|x| x.trim().trim_end_matches(',').trim().to_string()).filter(|x| !x.is_empty()).collect()
    };
    let decl = |path: &str, name: &str, ty: &str| -> Doc {
        let s = code(path);
        let lines: Vec<&str> = s.lines().collect();
        let i = lines.iter().position(|l| l.starts_with(&format!("pub const {name}: {ty}"))).unwrap_or_else(|| panic!("{name}: {ty} in {path}"));
        doc_above(path, &lines, i)
    };
    let mut files = BTreeSet::new();
    for p in list("src/provider.rs", "Provider") {
        let m = p.trim_start_matches("crate::").rsplit_once("::").unwrap().0.replace("::", "/");
        files.insert(format!("src/{m}.rs"));
        out.push((file_doc(&format!("src/{m}.rs")), PROVIDER));
    }
    let checks = crate::checks::ALL.len();
    let names = list("src/checks.rs", "CheckDecl");
    assert_eq!(names.len(), checks, "checks::ALL read from the source");
    for c in names {
        out.push((decl("src/checks.rs", &c, "CheckDecl"), CHECK));
    }
    let holders = list("src/holders/mod.rs", "Holder");
    assert_eq!(holders.len(), crate::holders::ALL.len(), "holders::ALL read from the source");
    for h in holders {
        let (m, name) = h.rsplit_once("::").unwrap();
        out.push((decl(&format!("src/holders/{m}.rs"), name, "Holder"), HOLDER));
    }
    for e in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform")).unwrap().flatten() {
        let path = format!("src/platform/{}", e.file_name().to_string_lossy());
        if code(&path).contains("pub fn can(m: crate::model::Method)") {
            out.push((file_doc(&path), PLATFORM));
        }
    }
    // A kind is a line of its own, where its id is written or named by a const of its file.
    files.insert("src/worktree_builds.rs".into());
    let mut found = BTreeSet::new();
    for path in &files {
        let s = code(path);
        let lines: Vec<&str> = s.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            let n = l.matches("Kind { id: ").count();
            if n == 0 {
                continue;
            }
            assert_eq!(n, 1, "{path}:{}: one kind a line, so each has its comment", i + 1);
            let after = &l[l.find("Kind { id: ").unwrap() + 11..];
            let id = match after.strip_prefix('"') {
                Some(rest) => rest[..rest.find('"').unwrap()].to_string(),
                None => {
                    let c = &after[..after.find(',').unwrap()];
                    let at = s.find(&format!("const {c}: &str = \"")).unwrap_or_else(|| panic!("{path}: const {c}"));
                    let rest = &s[at..];
                    let rest = &rest[rest.find('"').unwrap() + 1..];
                    rest[..rest.find('"').unwrap()].to_string()
                }
            };
            found.insert(id);
            out.push((doc_above(path, &lines, i), KIND));
        }
    }
    let kinds: BTreeSet<String> = crate::provider::kinds().map(|k| k.id.to_string()).collect();
    assert_eq!(found, kinds, "every kind found on a line of its own");
    out
}

/// Every provider, check, holder, platform and kind has its comment, under its headings.
#[test]
fn every_module_is_documented_in_its_form() {
    let mut bad = Vec::new();
    for (d, want) in documented() {
        let have = headings(&d, want);
        let names: Vec<&str> = have.iter().map(|(h, _)| h.as_str()).collect();
        let missing: Vec<&&str> = want.iter().filter(|w| !names.contains(w)).collect();
        if !missing.is_empty() {
            bad.push(format!("{}: missing {missing:?}", d.at));
        } else if let Some((h, _)) = have.iter().find(|(_, said)| said.trim().is_empty()) {
            bad.push(format!("{}: {h} says nothing (say \"none\")", d.at));
        } else if names.last() != Some(&"Tested by") {
            bad.push(format!("{}: doesn't end with Tested by", d.at));
        }
    }
    assert!(bad.is_empty(), "{} modules out of the form:\n{}", bad.len(), bad.join("\n"));
}

/// What `Tested by` says: each `file.rs` and the tests named after it, in that file.
fn tested_by(said: &str) -> Vec<(String, String)> {
    let mut file = String::new();
    let mut out = Vec::new();
    for t in said.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()) {
        if t.ends_with(".rs") {
            file = t.to_string();
        } else if t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            out.push((file.clone(), t.to_string()));
        }
    }
    out
}

/// Every test a module's comment names is a test in the file it names.
#[test]
fn every_test_a_module_names_exists() {
    let mut bad = Vec::new();
    for (d, sort) in documented() {
        let Some((_, said)) = headings(&d, sort).into_iter().find(|(h, _)| h == "Tested by") else { continue };
        let named = tested_by(&said);
        if named.is_empty() {
            bad.push(format!("{}: Tested by names no test", d.at));
        }
        for (file, test) in named {
            let ok = !file.is_empty() && Path::new(env!("CARGO_MANIFEST_DIR")).join(&file).is_file() && {
                let s = source(&file);
                s.contains(&format!("fn {test}()")) && s.split(&format!("fn {test}()")).next().is_some_and(|before| before.trim_end().rsplit('\n').take(6).any(|l| l.contains("#[test]")))
            };
            if !ok {
                bad.push(format!("{}: no test {test} in {}", d.at, if file.is_empty() { "(no file named)" } else { &file }));
            }
        }
    }
    assert!(bad.is_empty(), "{} names that aren't tests:\n{}", bad.len(), bad.join("\n"));
}

/// A heading's anchor, as GitHub makes it: lower case, its letters, digits, `-` and `_`,
/// a space a `-`, the rest dropped.
fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

/// The anchors of a Markdown file's headings, a repeated one numbered as GitHub does.
fn anchors(md: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut fenced = false;
    for l in md.lines() {
        if l.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if fenced || !l.starts_with('#') {
            continue;
        }
        let a = anchor(l.trim_start_matches('#'));
        let mut name = a.clone();
        let mut n = 0;
        while out.contains(&name) {
            n += 1;
            name = format!("{a}-{n}");
        }
        out.insert(name);
    }
    out
}

/// Every relative link in `docs/` and `docs/he/` reaches a file, and its anchor a heading.
#[test]
fn every_link_in_the_docs_resolves() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut bad = Vec::new();
    for dir in ["docs", "docs/he"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "md") {
                continue;
            }
            let md = std::fs::read_to_string(&path).unwrap();
            let mut fenced = false;
            for (n, l) in md.lines().enumerate() {
                if l.trim_start().starts_with("```") {
                    fenced = !fenced;
                }
                if fenced {
                    continue;
                }
                let mut rest = l;
                while let Some(i) = rest.find("](") {
                    rest = &rest[i + 2..];
                    let Some(j) = rest.find(')') else { break };
                    let link = &rest[..j];
                    rest = &rest[j..];
                    if link.contains("://") || link.starts_with("mailto:") || link.contains(' ') {
                        continue;
                    }
                    let (file, hash) = link.split_once('#').unwrap_or((link, ""));
                    let target = if file.is_empty() { path.clone() } else { path.parent().unwrap().join(file) };
                    let at = format!("{}:{}: {link}", path.strip_prefix(&root).unwrap().display(), n + 1);
                    if !target.exists() {
                        bad.push(format!("{at}: no such file"));
                    } else if !hash.is_empty() && target.extension().is_some_and(|x| x == "md") {
                        let want = hash.to_lowercase();
                        let have = anchors(&std::fs::read_to_string(&target).unwrap());
                        if !have.contains(&want) && !have.contains(&percent_decode(&want)) {
                            bad.push(format!("{at}: no such heading"));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} links that don't resolve:\n{}", bad.len(), bad.join("\n"));
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
