//! Every provider on one made-up machine (`fixture`). Each provider has its own tests for its
//! rules; this runs them all together through the scan, the way they run for a user, checks
//! what every resource must carry whoever found it, and compares every answer with the one
//! written in `tests/fixture/answers-<layout>.json`. A kind added without something on the
//! machine to find fails here. Everything is in a temp dir; nothing real is touched.
//!
//! When a change means to change an answer, write the files again and commit them with it:
//! `SPAREKIT_WRITE_ANSWERS=1 cargo test -p sparekit-core --test providers`. Their diff is
//! what the change did.
//!
//! On Windows the Linux layout answers what `answers-linux.json` says, but for what Windows
//! doesn't carry out yet, and the Windows layout answers as the Linux one (stage 9.3).

mod fixture;

use fixture::{Layout, Machine};
use sparekit_core::Resource;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

#[test]
fn every_provider_runs_on_one_machine_and_every_resource_carries_its_evidence() {
    let m = Machine::full(Layout::this());
    let base = m.home.clone();
    let r = m.scan();

    let every: Vec<&Resource> = m.mine(&r);
    let kinds: BTreeSet<&str> = every.iter().map(|i| i.kind.as_str()).collect();
    // One of each provider's, at least.
    for k in ["worktree", "worktree-build", "build-dir", "cache", "xcode-derived", "ai-model", "agent-temp", "android-avd", "vm"] {
        if m.layout != Layout::Mac && MAC_ONLY.contains(&k) {
            continue;
        }
        assert!(kinds.contains(k), "nothing of kind {k}: found {kinds:?}");
    }
    let mut ids = BTreeSet::new();
    for i in &every {
        let who = format!("{} {}", i.kind, i.name);
        assert!(ids.insert(i.id.clone()), "{who}: its id is another's too");
        assert!(!i.key.is_empty(), "{who}: no key");
        // What can be removed or stopped is checked to be the same thing right before.
        assert!(i.method == "none" || !i.fingerprint.is_empty(), "{who}: no fingerprint to recheck");
        // What was asked about it, and the verdict that follows from the answers.
        assert!(!i.evidence.is_empty(), "{who}: no evidence");
        assert!(!i.outcome.is_empty(), "{who}: no verdict");
        assert!(!i.removable || i.holdings.is_empty(), "{who}: removable with {:?}", i.holdings);
        assert!(!i.removable || i.method != "none", "{who}: removable with no way to remove it");
        for f in i.facts.iter().chain(&i.holdings) {
            assert_ne!(sparekit_core::fact_en(f), f.code, "{who}: {} isn't said in words", f.code);
        }
        // Inside the folders the scan was given, or in the places the settings name.
        if let Some(p) = &i.path {
            assert!(p.starts_with(&base), "{who}: {} is outside the made-up machine", p.display());
        }
    }
    // Every source a provider looked at is said.
    assert!(r.scope.sources.iter().all(|s| !s.by.is_empty() && !s.code.is_empty()), "{:?}", r.scope.sources);
}

/// What only a Mac has a source for.
const MAC_ONLY: &[&str] = &["xcode-derived", "xcode-device-support", "xcode-archive", "ios-backup", "sim-device", "sim-runtime", "proc-simulator"];
/// Programs left behind: started only on macOS, where a program whose starter ended always
/// has the first process as its parent. On Linux a service manager may take it instead.
const LEFTOVERS: &[&str] = &["proc-mcp", "proc-dev", "proc-shell", "proc-emulator"];

fn kinds_of(m: &Machine) -> BTreeSet<String> {
    m.mine(&m.scan()).iter().map(|i| i.kind.clone()).collect()
}

#[test]
fn every_kind_has_a_resource_on_the_made_up_machine() {
    let all = sparekit_core::kind_ids();
    let missing = |m: &Machine, skip: &[&str]| -> Vec<&str> {
        let found = kinds_of(m);
        all.iter().copied().filter(|k| !skip.contains(k) && !found.contains(*k)).collect()
    };
    let mac = cfg!(target_os = "macos");
    if mac {
        let m = Machine::full(Layout::Mac);
        assert_eq!(missing(&m, &[]), Vec::<&str>::new(), "kinds with nothing on the Mac layout");
    }
    let skip: Vec<&str> = MAC_ONLY.iter().chain(if mac { &[][..] } else { LEFTOVERS }).copied().collect();
    for layout in [Layout::Linux, Layout::Windows] {
        let m = Machine::full(layout);
        assert_eq!(missing(&m, &skip), Vec::<&str>::new(), "kinds with nothing on the {layout:?} layout");
        // A Mac's own sources aren't looked for where the layout has none.
        let found = kinds_of(&m);
        assert!(MAC_ONLY.iter().all(|k| !found.contains(*k)), "{found:?}");
    }
}

fn answers_file(layout: Layout) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixture/answers-{}.json", layout.name()))
}

/// The scan's answers on `layout`, compared with the file: one line a resource, so a
/// difference is shown as the lines that changed.
fn compare(layout: Layout) -> Result<(), String> {
    let m = Machine::full(layout);
    let now = m.answers(&m.scan());
    let path = answers_file(layout);
    let lines = |v: &serde_json::Value| -> Vec<String> { v.as_array().unwrap().iter().map(|r| r.to_string()).collect() };
    if std::env::var_os("SPAREKIT_WRITE_ANSWERS").is_some() {
        fs::write(&path, format!("[\n{}\n]\n", lines(&now).join(",\n"))).unwrap();
        return Ok(());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let was: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    // What this system doesn't carry out yet is review (`not_here`), and otherwise answers
    // the same: offered becomes review, and what was kept for its reasons still is.
    let now = serde_json::Value::Array(now.as_array().unwrap().iter().map(|r| {
        let h: Vec<&serde_json::Value> = r["holdings"].as_array().unwrap().iter().filter(|c| *c != "not_here").collect();
        if h.len() == r["holdings"].as_array().unwrap().len() {
            return r.clone();
        }
        let mut r = r.clone();
        if h.is_empty() && r["answer"] == "review" {
            r["answer"] = "candidate".into();
        }
        r["holdings"] = h.into_iter().cloned().collect();
        r
    }).collect());
    let (was, now) = (lines(&was), lines(&now));
    if was == now {
        return Ok(());
    }
    let gone: Vec<&String> = was.iter().filter(|l| !now.contains(l)).collect();
    let new: Vec<&String> = now.iter().filter(|l| !was.contains(l)).collect();
    Err(format!(
        "the {} layout answers otherwise than {}:\n- {}\n+ {}",
        layout.name(),
        path.display(),
        gone.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n- "),
        new.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n+ ")
    ))
}

/// Every answer of the made-up machine is the one written in the repo. The Mac layout runs
/// on macOS: on another system its Xcode and simulators have no meaning. The Linux layout
/// runs everywhere; on Windows, what it doesn't carry out yet is review, and that alone
/// differs.
#[test]
fn the_fixture_answers_what_it_answered() {
    if cfg!(target_os = "macos") {
        compare(Layout::Mac).unwrap();
    }
    compare(Layout::Linux).unwrap();
}

/// The comparison catches a change: an answer edited by hand in the file fails it.
#[test]
fn the_fixture_comparison_fails_when_an_answer_is_changed() {
    let path = answers_file(Layout::Linux);
    let text = fs::read_to_string(&path).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let row = v.as_array_mut().unwrap().iter_mut().find(|r| r["answer"] == "candidate").expect("something is offered");
    row["answer"] = "protected".into();
    let m = Machine::full(Layout::Linux);
    let now = m.answers(&m.scan());
    assert_ne!(v, now, "an edited answer still compares equal");
}

/// What a layout answers, by name: without where each thing is, and without what only a
/// Mac has.
fn by_name(layout: Layout) -> Vec<serde_json::Value> {
    let m = Machine::full(layout);
    let mut rows: Vec<serde_json::Value> = m.answers(&m.scan()).as_array().unwrap().iter().map(|r| {
        let mut r = r.clone();
        r.as_object_mut().unwrap().remove("where");
        r
    }).collect();
    rows.retain(|r| !MAC_ONLY.contains(&r["kind"].as_str().unwrap()));
    rows.sort_by_key(|r| r.to_string());
    rows
}

/// The same resource answers the same, whichever system's places it is in.
#[test]
#[cfg(unix)] // the Mac layout's simulators are a shell script
fn the_linux_layout_answers_the_same() {
    assert_eq!(by_name(Layout::Mac), by_name(Layout::Linux));
}

/// Windows's places, the Recycle Bin among them, answer as Linux's, on every system.
#[test]
fn the_windows_layout_answers_the_same() {
    assert_eq!(by_name(Layout::Windows), by_name(Layout::Linux));
}

/// With one kind turned off, the answers differ only by it: its rows are gone, and what would
/// have removed one of them is kept, saying so. Each kind in turn.
#[test]
fn a_kind_turned_off_changes_only_its_own_rows_and_what_holds_them() {
    let m = Machine::full(Layout::Linux);
    let all = m.answers(&m.scan());
    let rows = |v: &serde_json::Value| v.as_array().unwrap().clone();
    for kind in kinds_of(&m) {
        let mut m = Machine::full(Layout::Linux);
        m.cfg.skip_kinds = vec![kind.clone()];
        let off = m.answers(&m.scan());
        for row in rows(&off) {
            assert_ne!(row["kind"], kind.as_str(), "{kind} is listed while it is off");
            let before = rows(&all).into_iter().find(|b| b["kind"] == row["kind"] && b["where"] == row["where"] && b["name"] == row["name"]);
            let Some(before) = before else { panic!("{kind} off: a new row {row}") };
            if before != row {
                let h = row["holdings"].as_array().unwrap();
                assert!(h.iter().any(|c| c == "reach_off"), "{kind} off changed {before} into {row}");
                assert_eq!(row["answer"], "protected", "{row}");
            }
        }
        let gone = rows(&all).iter().filter(|r| r["kind"] == kind.as_str()).count();
        assert_eq!(rows(&all).len() - gone, rows(&off).len(), "{kind} off left out other rows");
    }
}
