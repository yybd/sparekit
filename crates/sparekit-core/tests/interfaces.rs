//! The three interfaces and the four forms of the dialog say the same thing
//! (docs/interface.md). Each test works on the made-up machine of `fixture`, in a temp dir;
//! nothing is removed or stopped here: the dialogs are only built, never answered.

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
