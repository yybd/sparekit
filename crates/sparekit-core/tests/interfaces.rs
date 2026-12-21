//! The three interfaces and the four forms of the dialog say the same thing
//! (docs/interface.md). Each test works on the made-up machine of `fixture`, in a temp dir;
//! nothing is removed or stopped here: the dialogs are only built, never answered.
//!
//! Unix only until stage 9.3 opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

mod fixture;

use fixture::{git, Layout, Machine};
use sparekit_core::ask::{prepare, Verb};
use sparekit_core::said;
use sparekit_core::{ScanReport, State};

fn en() -> &'static sparekit_core::words::Words {
    sparekit_core::words::for_locale(Some("en"))
}

fn here() -> Layout {
    if cfg!(target_os = "macos") { Layout::Mac } else { Layout::Linux }
}

/// For every resource of the made-up machine, what the page reads (`/api/state` serves the
/// saved scan as its report), what `scan --json` prints (the report, as JSON) and what the
/// MCP tool returns give the same answer, holdings, loss and reach.
#[test]
fn the_three_interfaces_say_the_same() {
    let m = Machine::full(here());
    let scanned = m.scan();
    let page = State::new(&m.cfg.state_dir).load_scan().unwrap();
    let cli: ScanReport = serde_json::from_str(&serde_json::to_string(&scanned).unwrap()).unwrap();
    let mcp = said::summary(&page);
    let (a, b, c) = (said::all(&scanned), said::all(&page), said::all(&cli));
    assert!(a.len() > 20, "{}", a.len());
    assert_eq!(a, b, "the page's report says otherwise");
    assert_eq!(a, c, "scan --json says otherwise");
    for s in &b {
        let line = mcp.lines().find(|l| l.starts_with(&format!("{} ", s.id))).unwrap_or_else(|| panic!("{} isn't in the MCP result", s.id));
        assert!(line.ends_with(&s.line()), "{line}\n{}", s.line());
    }
    // The page reads the same fields the line is made of.
    let fields = |r: &ScanReport| -> Vec<serde_json::Value> {
        let v = serde_json::to_value(r).unwrap();
        ["worktrees", "items", "processes", "sessions"]
            .iter()
            .flat_map(|k| v[k].as_array().cloned().unwrap_or_default())
            .map(|x| serde_json::json!([x["id"], x["outcome"], x["holdings"], x["loses"], x["comes_back"], x["gone"], x["reach"], x["frees"]]))
            .collect()
    };
    assert_eq!(fields(&scanned), fields(&page));
    // Every answer is one of the four, said as the interfaces name them.
    for s in &b {
        assert!(["can go", "kept", "couldn't check", "yours to decide"].contains(&s.answer), "{s:?}");
    }
    assert!(b.iter().any(|s| s.answer == "yours to decide") && b.iter().any(|s| s.answer == "can go"));
}

/// The terminal prints and an agent's client shows the very question the app's window and
/// the system's alert show: its title, then what happens, what a group shares, each
/// resource, what it reaches, and last what was left out.
#[test]
fn the_dialog_says_the_same_in_every_form() {
    let m = Machine::full(here());
    let r = m.scan();
    let ids: Vec<String> = r.items.iter().filter(|i| i.removable && i.method.as_str() == "trash").take(3).map(|i| i.id.clone()).collect();
    assert!(!ids.is_empty());
    let p = prepare(&m.cfg, Verb::Remove, &ids, "test", en()).unwrap();
    let q = &p.question;
    let text = q.text();
    // The terminal and the agent's client both show `text`; the app's window and the alert
    // show the same groups and rows.
    assert!(text.starts_with(&q.title));
    let mut at = 0;
    for g in &q.groups {
        if !g.title.is_empty() {
            let i = text[at..].find(&g.title).unwrap_or_else(|| panic!("{} out of order", g.title));
            at += i;
        }
        for row in &g.rows {
            let i = text[at..].find(&row.name).unwrap_or_else(|| panic!("{} out of order", row.name));
            at += i;
            for l in &row.lines {
                assert!(text[at..].contains(&l.text), "{}", l.text);
            }
        }
    }
    // Each resource says what it loses, how it comes back where it isn't the Trash's, and
    // what can't come back.
    for row in q.groups.iter().flat_map(|g| &g.rows) {
        let labels: Vec<&str> = row.lines.iter().map(|l| l.label.as_str()).collect();
        assert!(labels.contains(&en().app.l_lost.as_str()), "{labels:?}");
        assert!(labels.contains(&en().app.l_gone.as_str()), "{labels:?}");
        let lost = labels.iter().position(|l| *l == en().app.l_lost).unwrap();
        let gone = labels.iter().position(|l| *l == en().app.l_gone).unwrap();
        assert!(lost < gone, "{labels:?}");
    }
    assert_eq!(p.ok.len(), ids.len());
}

/// Everything the action reaches is named: the build folders that go with a worktree, and
/// what changed since the tick is named last, with why.
#[test]
fn the_dialog_names_everything_the_action_reaches() {
    let m = Machine::full(here());
    let app = m.home.join("Developer/app");
    let side = app.join(".claude/worktrees/side");
    git(&app, &["worktree", "add", "-q", "-b", "side", side.to_str().unwrap()]);
    m.put("Developer/app/.claude/worktrees/side/node_modules/pkg/index.js", 64 * 1024);
    m.age();
    let r = m.scan();
    let wt = r.worktrees.iter().find(|w| w.path.as_deref() == Some(side.as_path())).expect("the worktree");
    assert!(wt.removable, "{:?}", wt.holdings);
    let done = r.worktrees.iter().find(|w| w.path.as_deref().is_some_and(|p| p.ends_with("worktrees/done"))).unwrap();
    let ids = vec![wt.id.clone(), done.id.clone()];
    // `done` gets work after the scan: left out, and said so.
    std::fs::write(done.path.as_ref().unwrap().join("new.txt"), "work").unwrap();
    let p = prepare(&m.cfg, Verb::Remove, &ids, "test", en()).unwrap();
    let text = p.question.text();
    // The list sits in a left-to-right isolate inside the line.
    let with = format!("{} \u{2066}node_modules", en().app.l_with);
    assert!(text.contains(&with), "{text}");
    let left = p.question.groups.last().unwrap();
    assert!(left.rows.iter().any(|r| r.name.contains("done")), "{text}");
    assert!(text.rfind("done").unwrap() > text.find(&with).unwrap(), "left out comes last: {text}");
    assert_eq!(p.ok.len(), 1);
}

const MCP: &str = include_str!("../../sparekit-mcp/src/main.rs");
const CLI: &str = include_str!("../../sparekit/src/main.rs");

/// The tools' schemas, as the MCP server sends them.
fn tool_schemas() -> serde_json::Value {
    serde_json::from_str(include_str!("../../sparekit-mcp/src/tools.json")).unwrap()
}

/// No interface acts on a path: the MCP tools take ids, the page's requests take ids, and an
/// id that is a path is no id anywhere.
#[test]
fn no_interface_takes_a_path() {
    let tools = tool_schemas();
    for t in tools["tools"].as_array().unwrap() {
        let props: Vec<&String> = t["inputSchema"]["properties"].as_object().map(|o| o.keys().collect()).unwrap_or_default();
        if ["remove", "stop", "restore"].contains(&t["name"].as_str().unwrap()) {
            assert!(props.iter().all(|p| *p == "ids" || *p == "dry_run"), "{}: {props:?}", t["name"]);
        }
    }
    for id in ["../x", "/tmp/x", "~/x", "a b", "x/y"] {
        let body = format!(r#"{{"verb":"remove","ids":["{id}"]}}"#);
        assert!(sparekit_core::ask::Request::parse(&body, "page").is_none(), "{id}");
    }
    let m = Machine::full(here());
    m.scan();
    let target = m.home.join("Developer/app");
    let r = sparekit_core::remove(&m.cfg, &[target.display().to_string()], true, "cli").unwrap();
    assert!(r.results.iter().all(|x| x.outcome == "refused"), "{:?}", r.results);
    assert!(target.exists());
}

/// No tool can say yes for the user: no field of any tool confirms, and the CLI's `--yes`
/// only says why it is gone.
#[test]
fn no_tool_confirms() {
    let tools = tool_schemas();
    let text = tools.to_string().to_lowercase();
    for word in ["\"confirm", "\"yes\"", "\"approve", "\"force", "\"token"] {
        assert!(!text.contains(word), "a tool takes {word}");
    }
    for verb in ["Remove", "Stop"] {
        let at = CLI.find(&format!("Cmd::{verb} {{")).unwrap();
        let arm = &CLI[at..at + 400];
        assert!(arm.contains("if yes {\n                return fail(NO_YES);"), "{verb}: {arm}");
    }
}

/// No tool writes the settings: only a person changes a rule or turns a kind on, in the app
/// or on the page, through its dialog.
#[test]
fn no_tool_writes_the_settings() {
    for (name, src) in [("MCP", MCP), ("CLI", CLI)] {
        for writer in ["settings::save", "save_all", "ask::rules", "Verb::Rules", "settings.json"] {
            assert!(!src.contains(writer), "the {name} writes the settings: {writer}");
        }
    }
    let names: Vec<String> = tool_schemas()["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["scan", "explain", "remove", "stop", "restore"]);
}

/// A process's arguments can hold a key or a token: no interface shows them. The report keeps
/// the program's name; the MCP result, the CLI's line and the dialog are made from it.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "the fixture's leftover processes are started on the Mac layout")]
fn no_interface_shows_a_command_line() {
    const SECRET: &str = "sk-fixture-0123456789";
    let mut m = Machine::full(here());
    let qemu = m.home.join("bin/qemu-system-aarch64");
    m.start(&qemu, &["-c", "sleep 90; :", "-avd", "Gone", "-api-key", SECRET]);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let r = m.scan();
    let json = serde_json::to_string(&r).unwrap();
    assert!(r.processes.iter().any(|p| p.kind == "proc-emulator"), "the emulator is listed");
    assert!(!json.contains(SECRET), "the report");
    assert!(!said::summary(&r).contains(SECRET), "the MCP result");
    let ids: Vec<String> = r.processes.iter().filter(|p| p.removable).map(|p| p.id.clone()).collect();
    if !ids.is_empty() {
        let p = prepare(&m.cfg, Verb::Stop, &ids, "test", en()).unwrap();
        assert!(!p.question.text().contains(SECRET), "the dialog");
    }
    let state = std::fs::read_to_string(m.cfg.state_dir.join("scan.json")).unwrap_or_default();
    assert!(!state.contains(SECRET), "the saved scan the page reads");
}

const PAGE: &str = include_str!("../src/page.html");

/// A function of the page, whole, as the page has it.
fn page_fn(name: &str) -> &'static str {
    let start = PAGE.find(&format!("function {name}(")).unwrap_or_else(|| panic!("the page has no {name}"));
    let end = start + PAGE[start..].find("\n}\n").unwrap() + 2;
    &PAGE[start..end]
}

/// Run `js` in node with `input` on its stdin, and give what it prints. None, said, where
/// there is no node: CI has one.
pub fn node(js: &str, input: &str) -> Option<String> {
    use std::io::Write;
    let child = std::process::Command::new("node")
        .args(["-e", js])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        eprintln!("node isn't on this machine: the page's part of this test was skipped");
        return None;
    };
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8(out.stdout).unwrap())
}

/// What the page's modules view shows for this scan: each list's ids in order, with the
/// broken ones marked `!`.
fn page_modules(cfg: &sparekit_core::Config, r: &ScanReport) -> Option<serde_json::Value> {
    let js = format!(
        "{}\nconst i = JSON.parse(require('fs').readFileSync(0, 'utf8'));\n\
         const m = modulesModel(i.decl, i.report, (k, a) => k + ' ' + JSON.stringify(a || {{}}));\n\
         console.log(JSON.stringify({{broken: m.broken, lists: Object.fromEntries(m.lists.map(([h, rows]) => [h, rows.map(x => (x.broken ? '!' : '') + x.id)]))}}));",
        page_fn("modulesModel")
    );
    let input = serde_json::json!({"decl": sparekit_core::modules::declared(cfg), "report": r}).to_string();
    node(&js, &input).map(|s| serde_json::from_str(&s).unwrap())
}

/// Every provider, check, holder, kind and method is in the modules view: in what the page
/// is given, in the report, in `sparekit modules` and on the page.
#[test]
fn every_module_is_in_the_modules_view() {
    let m = Machine::full(here());
    let r = m.scan();
    let decl = sparekit_core::modules::declared(&m.cfg);
    let view = sparekit_core::modules::view_en(&m.cfg, &r.modules, &r);
    let page = page_modules(&m.cfg, &r);
    let ids = |v: &serde_json::Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect() };
    // What the code declares: `modules::tests` holds that this names every module.
    let lists: [(&str, &str, Vec<String>); 4] =
        [("providers", "modProviders"), ("checks", "modChecks"), ("holders", "modHolders"), ("kinds", "modKinds")].map(|(l, h)| (l, h, ids(&decl[l])));
    let run = serde_json::to_value(&r.modules).unwrap();
    for (list, head, every) in &lists {
        assert!(!every.is_empty());
        if *list != "kinds" {
            assert_eq!(&ids(&run[list]), every, "the report's {list}");
        }
        for id in every {
            assert!(view.lines().any(|l| l.trim_start_matches(['!', ' ']).starts_with(&format!("{id} "))), "sparekit modules lacks {id}");
            if let Some(p) = &page {
                assert!(p["lists"][head].as_array().unwrap().iter().any(|x| x.as_str().unwrap().trim_start_matches('!') == id), "the page lacks {id}");
            }
        }
    }
    // Every method of the platform, as the report has them.
    assert_eq!(r.modules.platform.methods.len(), 8);
    for (m, _) in &r.modules.platform.methods {
        assert!(view.contains(&format!("{m}:")), "{m}");
        if let Some(p) = &page {
            assert!(p["lists"]["modPlatform"].as_array().unwrap().iter().any(|x| x.as_str().unwrap().trim_start_matches('!') == m));
        }
    }
}

/// Codex's records broken, simctl gone and a claim file half written: the holder, the
/// provider and the check that didn't do their work come first in their lists and are
/// marked, on the page, in `sparekit modules` and in the MCP result.
#[test]
fn a_holder_whose_records_are_broken_is_first_and_marked() {
    let mut m = Machine::full(here());
    let codex = m.home.join(".codex-broken");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(codex.join("state_5.sqlite"), "not a database").unwrap();
    m.cfg.chat_dir("codex", codex);
    m.cfg.simctl = Some(vec![m.home.join("no-such-simctl").to_string_lossy().into_owned()]);
    let claims = m.cfg.state_dir.join("claims");
    std::fs::create_dir_all(&claims).unwrap();
    std::fs::write(claims.join("broken.json"), "{ half a file").unwrap();
    let r = m.scan();
    let source = r.scope.sources.iter().any(|s| s.code == "s_simctl_unavailable");

    // sparekit modules
    let view = sparekit_core::modules::view_en(&m.cfg, &r.modules, &r);
    let first_of = |head: &str| -> String {
        let at = view.find(&format!("\n{head}\n")).unwrap_or_else(|| panic!("{head}: {view}"));
        view[at + head.len() + 2..].lines().next().unwrap().to_string()
    };
    assert!(first_of("Holders").starts_with("! codex"), "{view}");
    assert!(first_of("Checks").starts_with("! "), "{view}");
    assert!(view.lines().any(|l| l.starts_with("! claims")), "{view}");
    if source {
        assert!(first_of("Providers").starts_with("! devices"), "{view}");
    }
    assert!(view.lines().next().unwrap().contains("didn't do their work"));

    // The MCP result
    let mcp = said::summary(&r);
    assert!(mcp.contains("module: Codex's chats records couldn't be read"), "{mcp}");
    assert!(mcp.contains("module: check claims couldn't look at"), "{mcp}");
    if source {
        assert!(mcp.contains("module: provider devices:"), "{mcp}");
    }

    // The page
    if let Some(p) = page_modules(&m.cfg, &r) {
        assert_eq!(p["lists"]["modHolders"][0], "!codex", "{p}");
        let checks: Vec<&str> = p["lists"]["modChecks"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        let marked = checks.iter().take_while(|x| x.starts_with('!')).count();
        assert!(checks[..marked].contains(&"!claims"), "{checks:?}");
        if source {
            assert_eq!(p["lists"]["modProviders"][0], "!devices", "{p}");
        }
        assert!(p["broken"].as_u64().unwrap() >= 2 + source as u64, "{p}");
    }
}

/// The modules view reads; the only things it lets a person change are the ones they could
/// already change: a kind's switch (and the thresholds, beside it on the Rules screen).
#[test]
fn the_modules_view_changes_nothing_but_a_switch_and_a_threshold() {
    for name in ["modulesModel", "renderModules"] {
        let f = page_fn(name);
        for call in ["fetch(", "post(", "/api/", "askRules", "localStorage.setItem(\"sparekit.advanced\""] {
            assert!(!f.contains(call), "{name} calls {call}");
        }
    }
    // Its one control besides its own tick is the kind's switch the Rules screen has.
    let render = page_fn("renderModules");
    assert_eq!(render.matches("el(\"input\"").count(), 0, "no control of its own");
    assert!(render.contains("kindSwitch("));
    // `sparekit modules` only prints, and no tool touches a module.
    let at = CLI.find("Cmd::Modules { json } => {").unwrap();
    let arm = &CLI[at..at + CLI[at..].find("\n        }\n").unwrap()];
    for writer in ["save", "write", "remove", "set_"] {
        assert!(!arm.contains(writer), "{arm}");
    }
    assert!(!tool_schemas().to_string().contains("module"));
}

/// Each row of interface.md's "The states of a screen": the page given that state, through
/// its own `screenState`, and what it shows.
#[test]
fn every_state_of_a_screen_shows_what_it_says() {
    use serde_json::json;
    let m = Machine::full(here());
    let r = serde_json::to_value(m.scan()).unwrap();
    let with = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut x = r.clone();
        f(&mut x);
        x
    };
    let nothing = with(&|x| {
        for list in ["worktrees", "items"] {
            for it in x[list].as_array_mut().unwrap() {
                it["removable"] = json!(false);
            }
        }
    });
    let locked = with(&|x| x["settings_error"] = json!("settings.json couldn't be read: expected value at line 1"));
    let base = json!({"now": 1000, "scanning": false, "next_scan_at": 0, "last_error": null});
    let state = |report: &serde_json::Value, extra: serde_json::Value| {
        let mut d = base.clone();
        d["report"] = report.clone();
        for (k, v) in extra.as_object().unwrap() {
            d[k] = v.clone();
        }
        d
    };
    // (row, data, can the page ask, the last request)
    let cases = [
        ("no scan yet", state(&json!(null), json!({"scanning": true})), true, json!(null)),
        ("scanning, with an earlier scan", state(&r, json!({"scanning": true})), true, json!(null)),
        ("the scan failed", state(&r, json!({"last_error": "the disk couldn't be read"})), true, json!(null)),
        ("nothing can go", state(&nothing, json!({})), true, json!(null)),
        ("a source couldn't be read", state(&r, json!({})), true, json!(null)),
        ("the settings can't be read", state(&locked, json!({})), true, json!(null)),
        ("another machine or version", state(&json!(null), json!({})), true, json!(null)),
        ("the page can't ask", state(&r, json!({})), false, json!(null)),
        ("a request is with the person", state(&r, json!({})), true, json!({"state": "asking", "verb": "remove"})),
        ("a request ended", state(&r, json!({})), true, json!({"state": "done", "verb": "remove", "done": ["a"], "kept": [{"id": "b", "why": "changed"}]})),
        ("a resource changed since the scan", state(&r, json!({})), true, json!({"state": "done", "verb": "remove", "done": [], "kept": [{"id": "b", "because": [{"code": "tree_dirty", "args": {"n": "1"}}]}]})),
        ("the MCP's own page", state(&r, json!({})), true, json!(null)),
    ];
    let js = format!(
        "{}\nconst cases = JSON.parse(require('fs').readFileSync(0, 'utf8'));\n\
         console.log(JSON.stringify(cases.map(([d, can, req]) => screenState(d, can, req))));",
        page_fn("screenState")
    );
    let input = serde_json::to_string(&cases.iter().map(|(_, d, can, req)| json!([d, can, req])).collect::<Vec<_>>()).unwrap();
    let Some(out) = node(&js, &input) else { return };
    let got: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    let says = |s: &serde_json::Value| -> Vec<String> { s["status"].as_array().unwrap().iter().map(|x| x[0].as_str().unwrap().to_string()).collect() };
    for ((row, ..), s) in cases.iter().zip(&got) {
        match *row {
            "no scan yet" => {
                assert_eq!(says(s), ["scanning"], "{row}");
                assert!(s["empty"] == "firstScan" && s["totals"] == false && s["ticks"] == false, "{row}: {s}");
            }
            "scanning, with an earlier scan" => {
                assert_eq!(says(s), ["scanning", "scanned"], "{row}: the earlier scan, marked with its time");
                assert!(s["ticks"] == true && s["act"] == true && s["totals"] == true, "{row}: {s}");
            }
            "the scan failed" => assert!(s["error"] == "the disk couldn't be read" && s["totals"] == true, "{row}: {s}"),
            "nothing can go" => assert!(s["empty"] == "nothingCan", "{row}: {s}"),
            "a source couldn't be read" => {
                // What couldn't be checked stays as "couldn't check", and its source is named.
                let all: Vec<&serde_json::Value> = ["worktrees", "items", "processes", "sessions"].iter().flat_map(|k| r[k].as_array().unwrap()).collect();
                assert!(all.iter().filter(|x| x["outcome"] == "missing").all(|x| x["stays"] == "unchecked" && x["removable"] == false));
                assert!(!r["scope"]["sources"].as_array().unwrap().is_empty());
            }
            "the settings can't be read" => {
                assert!(s["locked"].as_str().unwrap().contains("settings.json"), "{row}: {s}");
                assert!(s["ticks"] == false && s["act"] == false, "{row}: {s}");
            }
            "another machine or version" => assert!(s["empty"] == "firstScan" && s["totals"] == false, "{row}: {s}"),
            "the page can't ask" => assert!(s["act"] == false && s["commands"] == true, "{row}: {s}"),
            "a request is with the person" => assert!(s["open"] == true && s["act"] == false, "{row}: {s}"),
            "a request ended" | "a resource changed since the scan" => assert!(s["open"] == false && s["act"] == true, "{row}: {s}"),
            // The same state as the app's page given the same scan.
            "the MCP's own page" => assert_eq!(s, &got[4], "{row}"),
            _ => unreachable!(),
        }
    }
    // The page tells what the dialog left out, and why, from the request's `kept`.
    assert!(page_fn("renderSaid").contains("k.because") && page_fn("renderSaid").contains("backButton(h)"));
    // Another computer's scan or another version's isn't served: /api/state reads only a scan
    // to act on, and an old one isn't read.
    assert!(include_str!("../src/web.rs").contains(".scan_to_act_on()\n                .ok()"));
    std::fs::write(m.cfg.state_dir.join("last-scan.json"), r#"{"version": 1}"#).unwrap();
    assert!(State::new(&m.cfg.state_dir).scan_to_act_on().is_err());
    // The MCP server serves the same page when the app isn't running.
    assert!(MCP.contains("web::start("));
}

/// The look (interface.md): type, space and hairlines carry the structure, with no framed
/// box, pill or accent stripe; red is only for a loss of the user's own.
#[test]
fn the_page_keeps_its_look() {
    let css = &PAGE[PAGE.find("<style>").unwrap()..PAGE.find("</style>").unwrap()];
    for rule in css.split('}') {
        let (sel, body) = rule.split_once('{').unwrap_or(("", ""));
        let body = body.replace(' ', "");
        // No pill: nothing is rounded.
        if let Some(at) = body.find("border-radius:") {
            assert!(body[at + 14..].starts_with('0'), "{sel} is rounded");
        }
        // No framed box: a border is a hairline on one or two sides, never all four.
        if let Some(at) = body.find("border:") {
            let v = &body[at + 7..];
            assert!(v.starts_with('0') || v.starts_with("none") || body.contains("border-width:1px0") || body.contains("border-width:0"), "{sel} is framed: {body}");
        }
        // No accent stripe: no border on the start side alone.
        for side in ["border-left:", "border-right:", "border-inline-start:", "border-inline-end:"] {
            assert!(!body.contains(side), "{sel} has a stripe");
        }
        if body.contains("var(--bad)") {
            assert_eq!(sel.trim(), ".lost", "red outside a loss of the user's own: {sel}");
        }
    }
}

/// The page and the dialog mark the same losses as the user's own: their two lists of what
/// isn't are the same.
#[test]
fn the_page_and_the_dialog_mark_the_same_losses() {
    let ask = include_str!("../src/ask.rs");
    let quoted = |s: &str| -> Vec<String> {
        let mut v: Vec<String> = s.split('"').skip(1).step_by(2).map(String::from).collect();
        v.sort();
        v
    };
    let between = |src: &'static str, from: &str, to: &str| -> &'static str {
        let a = src.find(from).unwrap_or_else(|| panic!("{from}")) + from.len();
        &src[a..a + src[a..].find(to).unwrap()]
    };
    assert_eq!(
        quoted(between(ask, "const NOTHING_LOST: &[&str] = &[", "];")),
        quoted(between(PAGE, "const losesMine = i.loses.some(f => ![", "].includes")),
        "what isn't a loss of the user's own"
    );
    assert_eq!(
        quoted(between(ask, "const GONE_NOT_MINE: &[&str] = &[", "];")),
        quoted(between(PAGE, "const GONE_NOT_MINE = [", "];")),
        "what can't come back and isn't the user's"
    );
}
