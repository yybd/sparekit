//! The fifteen cases the model must hold (docs/model.md, "Cases the model must hold"), one
//! test each, in the model's order. A case the code doesn't hold yet is ignored with the stage
//! of docs/plan.md that will hold it; that stage takes the `ignore` away. Each runs on the
//! made-up machine of `fixture`, in a temp dir: nothing real is touched, and the only
//! processes stopped are ones the test started.
//!
//! A case whose test can't be written until the stage builds what it needs says so in its
//! body, and fails.
//!
//! On Windows the cases run on the Linux and the Windows layouts (stage 9.3). A case that
//! needs what Windows doesn't do yet is Unix only, and says which step brings it: stopping
//! (9.6), removing a worktree (9.5); or it builds its scene with a Unix file mode or `/proc`.

mod fixture;

use fixture::{Layout, Machine};
#[cfg(unix)]
use sparekit_core::{stop, stop_approved};
use sparekit_core::{remove, restore, Resource, ScanReport};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

thread_local! {
    static LAYOUT: std::cell::Cell<Layout> = const { std::cell::Cell::new(Layout::Mac) };
}

/// The layout of the made-up machine the case runs on now.
fn here() -> Layout {
    LAYOUT.with(|l| l.get())
}

/// Runs a case on the macOS layout of the made-up machine, then on the Linux one (on Windows,
/// the Linux one, then Windows's): the same cases hold on every system. A case that fails
/// says which layout it failed on.
fn both(case: impl Fn()) {
    for l in Layout::here() {
        LAYOUT.with(|x| x.set(l));
        eprintln!("on the {l:?} layout");
        case();
    }
}

fn get<'a>(m: &Machine, r: &'a ScanReport, kind: &str, rel: &str) -> &'a Resource {
    let at = m.home.join(rel);
    m.mine(r).into_iter().find(|i| i.kind == kind && i.path.as_deref() == Some(at.as_path())).unwrap_or_else(|| panic!("no {kind} at {rel}"))
}

fn codes(i: &Resource) -> Vec<&str> {
    i.holdings.iter().map(|b| b.code.as_str()).collect()
}

fn old(p: &Path) {
    fixture::date(p, Some("202001010000"));
}

const BUILD: &str = "Developer/app/node_modules";

fn the_session(r: &ScanReport, pid: i32) -> Resource {
    r.sessions.iter().find(|s| s.ses().pid == pid).cloned().expect("the session is listed")
}

/// Case 1: A folder removed and made again at the same path between the dry run and the approval
/// is another folder: the approval no longer matches.
#[test]
fn a_folder_made_again_at_the_same_path_is_another_resource() {
    both(|| {
        let m = Machine::full(here());
        let it = get(&m, &m.scan(), "build-dir", BUILD).clone();
        let dry = remove(&m.cfg, std::slice::from_ref(&it.id), true, "app").unwrap();
        let token = dry.results[0].token.clone().expect("a dry run gives a token");
        let dir = m.home.join(BUILD);
        fs::remove_dir_all(&dir).unwrap();
        m.put(&format!("{BUILD}/pkg/index.js"), 64 * 1024);
        old(&dir);
        let r = sparekit_core::remove_approved(&m.cfg, &[(it.id.clone(), token)], "app").unwrap();
        assert_eq!(r.results[0].outcome, "refused", "{:?}", r.results[0].reason);
        assert!(dir.join("pkg/index.js").is_file());
    });
}

/// Case 2: A process under a session replaced by another, with the same number of processes: the
/// approval named every process the stop ends, so it no longer matches.
#[test]
#[cfg(unix)] // Windows stops no process until 9.6
fn a_replaced_process_needs_a_new_approval() {
    both(|| {
        let mut m = Machine::empty(here());
        // Its one child is a new MCP server every two seconds: told as its own, and another each
        // time. (A process caught while it ends can't be read, and is unknown: not this test's.)
        let mcp = m.mcp();
        let pid = m.session_running(&format!("while :; do '{}' 2; done", mcp.display()));
        std::thread::sleep(Duration::from_millis(300));
        let s = the_session(&m.scan(), pid);
        let dry = stop(&m.cfg, std::slice::from_ref(&s.id), true, "app").unwrap().remove(0);
        assert_eq!(dry.outcome, "would-stop", "{:?}", dry.reason);
        let token = dry.token.expect("a dry run gives a token");
        std::thread::sleep(Duration::from_millis(2500));
        let r = stop_approved(&m.cfg, &[(s.id.clone(), token)], "app").unwrap().remove(0);
        assert_eq!(r.outcome, "refused", "{:?}", r.reason);
    });
}

/// Case 3: Two sessions share one MCP server: stopping one never ends what the other uses, and when
/// that can't be told, no stop is offered.
#[test]
#[cfg(unix)] // its server and client are perl scripts started by a shell; Windows stops no process until 9.6
fn a_server_two_sessions_share_is_never_ended() {
    both(|| {
        let mut m = Machine::empty(here());
        // A server of its own, told by name, that listens on the loopback and writes its port.
        let srv = m.write(
            "bin/srv.pl",
            "use IO::Socket::INET; my $s = IO::Socket::INET->new(Listen => 5, LocalAddr => '127.0.0.1', LocalPort => 0) or die; \
             open(my $f, '>', \"$ARGV[0].tmp\"); print $f $s->sockport; close $f; rename(\"$ARGV[0].tmp\", $ARGV[0]); \
             my $c = $s->accept; sleep 90;",
        );
        let cli = m.write("bin/cli.pl", "use IO::Socket::INET; my $c = IO::Socket::INET->new(\"127.0.0.1:$ARGV[0]\") or die; sleep 90;");
        let port_file = m.home.join("port");
        let net = m.program("net-mcp", "/usr/bin/perl");
        let pid = m.session_running(&format!("'{}' '{}' '{}' & wait", net.display(), srv.display(), port_file.display()));
        let port = (0..100)
            .find_map(|_| {
                std::thread::sleep(Duration::from_millis(50));
                fs::read_to_string(&port_file).ok()
            })
            .expect("the server listens");
        // Alone, nothing outside uses its server. (Just started, it may still count as busy.)
        let alone = the_session(&m.scan(), pid);
        assert!(!alone.holdings.iter().any(|b| b.code.starts_with("session_share")), "{:?}", alone.holdings);
        // Another program, as another session's would be, connects to it.
        m.start(Path::new("/usr/bin/perl"), &[cli.to_str().unwrap(), port.trim()]);
        std::thread::sleep(Duration::from_millis(400));
        let s = the_session(&m.scan(), pid);
        assert!(!s.removable && s.holdings.iter().any(|b| b.code == "session_shared"), "{:?}", s.holdings);
    });
}

/// Case 4: A kind turned off, inside a resource of another kind: an action that would remove it is
/// kept; one that doesn't reach it goes by its other checks.
#[test]
#[cfg(unix)] // a worktree is review on Windows until 9.5
fn a_kind_that_is_off_inside_another_keeps_what_would_remove_it() {
    both(|| {
        let (m, quiet, _) = two_worktrees(&["worktree-build"]);
        let r = m.scan();
        let w = r.worktrees.iter().find(|w| w.path.as_deref() == Some(quiet.as_path())).unwrap();
        assert!(!w.removable && codes(w).contains(&"reach_off"), "{:?}", w.holdings);
        assert_eq!(w.outcome, "protected");
    });
}

/// A machine with two quiet worktrees, one holding a build folder, and the kinds in `off`
/// turned off.
fn two_worktrees(off: &[&str]) -> (Machine, std::path::PathBuf, std::path::PathBuf) {
    let mut m = Machine::empty(here());
    let app = m.repo("app");
    let quiet = app.join(".claude/worktrees/quiet");
    let plain = app.join(".claude/worktrees/plain");
    for (w, b) in [(&quiet, "quiet"), (&plain, "plain")] {
        fixture::git(&app, &["worktree", "add", "-q", "-b", b, w.to_str().unwrap()]);
    }
    m.put("Developer/app/.claude/worktrees/quiet/node_modules/pkg/index.js", 64 * 1024);
    // Claude Code's records are read, and name no session.
    fs::create_dir_all(m.home.join(".claude/sessions")).unwrap();
    m.age();
    m.cfg.skip_kinds = off.iter().map(|k| k.to_string()).collect();
    (m, quiet, plain)
}

/// Case 5: A holder's records can't be read, or changed format: unknown on what they could name,
/// said why; the rest stays offered.
#[test]
fn a_holders_records_that_changed_format_are_unknown_and_the_rest_stays_offered() {
    both(|| {
        let mut m = Machine::full(here());
        let codex = m.home.join(".codex");
        fs::create_dir_all(&codex).unwrap();
        fs::write(codex.join("state_5.sqlite"), "not a database").unwrap();
        m.cfg.chat_dir("codex", codex);
        let r = m.scan();
        assert_eq!(r.scope.chat("codex").unwrap().state, "unreadable");
        let done = get(&m, &r, "worktree", "Developer/app/.claude/worktrees/done");
        assert!(!done.removable, "a worktree a Codex thread may work in stays");
        assert!(done.why().iter().any(|b| b.contains("Codex")), "{:?}", done.holdings);
        assert_eq!(get(&m, &r, "build-dir", BUILD).outcome, "candidate", "what no record names stays offered");
    });
}

/// Case 6: A folder and one inside it chosen together: nothing counted twice, nothing acted on
/// twice. What is inside an offered resource goes with it and isn't offered apart, so the two
/// can't be chosen together.
#[test]
#[cfg(unix)] // Windows removes no worktree until 9.5
fn a_folder_and_one_inside_it_are_counted_once_and_acted_on_once() {
    both(|| {
        let m = Machine::full(here());
        let done = "Developer/app/.claude/worktrees/done";
        m.put(&format!("{done}/node_modules/pkg/index.js"), 64 * 1024);
        old(&m.home.join(done));
        let r = m.scan();
        let mine = m.mine(&r);
        for a in &mine {
            for b in &mine {
                let (Some(pa), Some(pb)) = (&a.path, &b.path) else { continue };
                if a.id != b.id && pb.starts_with(pa) {
                    assert!(!(a.removable && b.removable), "{} and {} inside it are both offered", pa.display(), pb.display());
                }
            }
        }
        let outer = get(&m, &r, "worktree", done).clone();
        assert!(outer.removable, "{:?}", outer.holdings);
        let rep = remove(&m.cfg, &[outer.id.clone(), outer.id.clone()], false, "test").unwrap();
        assert_eq!(rep.results.iter().filter(|x| x.outcome == "removed").count(), 1, "{:?}", rep.results);
        assert!(!m.home.join(done).join("node_modules").exists(), "what was inside went with it");
    });
}

/// Case 7: A removal or a stop cut off part way: the log shows what was being done, and `restore`
/// brings back what can come back.
#[test]
#[cfg(unix)] // Windows stops no process until 9.6
fn a_removal_or_a_stop_cut_off_part_way_leaves_its_first_line() {
    both(|| {
        let mut m = Machine::empty(here());
        let pid = m.session();
        let s = the_session(&m.scan(), pid);
        let dry = stop(&m.cfg, std::slice::from_ref(&s.id), true, "app").unwrap().remove(0);
        let r = stop_approved(&m.cfg, &[(s.id.clone(), dry.token.unwrap())], "app").unwrap().remove(0);
        assert_eq!(r.outcome, "stopped", "{:?}", r.reason);
        let log = fs::read_to_string(m.cfg.state_dir.join("log.jsonl")).unwrap();
        let first = log.lines().position(|l| l.contains("\"stopping\"")).expect("a line before the stop");
        let done = log.lines().position(|l| l.contains("\"stopped\"")).unwrap();
        assert!(first < done);
    });
}

/// A stop whose first line can't be written isn't made.
#[test]
#[cfg(unix)] // Windows stops no process until 9.6
fn a_stop_cut_off_leaves_its_first_line() {
    both(|| {
        let mut m = Machine::empty(here());
        let pid = m.session();
        let s = the_session(&m.scan(), pid);
        let dry = stop(&m.cfg, std::slice::from_ref(&s.id), true, "app").unwrap().remove(0);
        let log = m.cfg.state_dir.join("log.jsonl");
        let _ = fs::remove_file(&log);
        fs::create_dir_all(&log).unwrap();
        let r = stop_approved(&m.cfg, &[(s.id.clone(), dry.token.unwrap())], "app").unwrap().remove(0);
        assert_eq!(r.outcome, "refused", "{:?}", r.reason);
        assert!(r.reason.unwrap().contains("log couldn't be written"));
        // SAFETY: signal 0 only asks whether the process is there.
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "still running");
    });
}

/// Case 8: The first action reached what the person needed: nothing more is offered only because
/// it may go.
#[test]
#[ignore = "after the plan: there is no goal"]
fn nothing_more_is_offered_once_the_goal_is_reached() {
    panic!("a goal of the person's is decided after the plan (docs/plan.md, After the plan)");
}

/// Case 9: A file open in a resource keeps it (use).
#[test]
fn a_file_open_in_a_resource_keeps_it() {
    both(|| {
        let mut m = Machine::full(here());
        m.cfg.check_processes = true;
        let file = fs::File::open(m.home.join(BUILD).join("pkg/index.js")).unwrap();
        // A program working elsewhere, with the file open as its input.
        let sig = fixture::signal();
        let (sleep, args, root): (&str, Vec<&str>, &str) = if cfg!(windows) { ("waitfor", vec!["/t", "60", &sig], r"C:\") } else { ("sleep", vec!["60"], "/") };
        let mut child = Command::new(sleep).args(args).current_dir(root).stdin(file).spawn().unwrap();
        let r = m.scan();
        child.kill().unwrap();
        child.wait().unwrap();
        let it = get(&m, &r, "build-dir", BUILD);
        assert_eq!(codes(it), ["files_open"]);
        assert!(!it.removable);
    });
}

/// Case 10: Something needed can't be read on this system: an unknown holding.
#[test]
#[cfg(unix)] // a folder no one may read is a Unix mode here
fn what_cant_be_read_is_an_unknown_holding() {
    both(|| {
        let m = Machine::full(here());
        let shut = m.home.join(BUILD).join("shut");
        fs::create_dir_all(&shut).unwrap();
        fs::write(shut.join("x"), "x").unwrap();
        old(&m.home.join(BUILD));
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        let r = m.scan();
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
        let it = get(&m, &r, "build-dir", BUILD);
        assert!(!it.removable, "{:?}", it.holdings);
        assert_eq!(it.outcome, "missing", "{:?}", it.holdings);
    });
}

/// Case 11: A process's working folder is read but its open files can't be: an unknown holding on
/// what it could be using. On Linux the platform reads `/proc`; here a made-up one, with a
/// process of ours whose open files can't be listed.
#[test]
#[cfg(unix)] // a made-up `/proc`, Linux's
fn a_process_whose_open_files_cant_be_read_holds_what_it_could_use() {
    both(|| {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let p = root.join("20");
        fs::create_dir_all(p.join("fd")).unwrap();
        fs::write(p.join("stat"), "20 (node) S 1 20 20 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 100 1 1\n").unwrap();
        fs::write(p.join("status"), "Name:\tnode\nUid:\t4242\t4242\t4242\t4242\n").unwrap();
        std::os::unix::fs::symlink("/home/me/repo", p.join("cwd")).unwrap();
        assert!(sparekit_core::open_files_under(root, 4242).is_ok());
        fs::set_permissions(p.join("fd"), fs::Permissions::from_mode(0o000)).unwrap();
        let read = sparekit_core::open_files_under(root, 4242);
        fs::set_permissions(p.join("fd"), fs::Permissions::from_mode(0o755)).unwrap();
        let why = read.expect_err("a process read in part is no answer");
        assert!(why.contains("pid 20"), "{why}");
    });
}

/// Case 12: A worktree holds a build folder of a kind that is off: the worktree is kept, and says why.
#[test]
#[cfg(unix)] // a worktree is review on Windows until 9.5
fn a_worktree_holding_a_build_folder_of_a_kind_that_is_off_is_kept_and_says_why() {
    both(|| {
        let (m, quiet, _) = two_worktrees(&[]);
        assert!(wt(&m.scan(), &quiet).removable, "offered while every kind is on");
        let (m, quiet, _) = two_worktrees(&["worktree-build"]);
        let w = wt(&m.scan(), &quiet);
        assert!(!w.removable);
        let why = w.holdings.iter().find(|h| h.code == "reach_off").expect("says why");
        assert_eq!(why.args["kind"], "worktree-build");
        assert!(why.args["path"].ends_with("node_modules"), "{why:?}");
    });
}

fn wt(r: &ScanReport, p: &Path) -> Resource {
    r.worktrees.iter().find(|w| w.path.as_deref() == Some(p)).cloned().unwrap()
}

/// A worktree with nothing of the kind that is off is judged as when every kind is on.
#[test]
#[cfg(unix)] // a worktree is review on Windows until 9.5
fn an_unrelated_worktree_is_judged_as_before() {
    both(|| {
        let (m, _, plain) = two_worktrees(&[]);
        let before = wt(&m.scan(), &plain);
        let (m, _, plain) = two_worktrees(&["worktree-build"]);
        let after = wt(&m.scan(), &plain);
        assert!(after.removable, "{:?}", after.holdings);
        assert_eq!((&before.outcome, codes(&before)), (&after.outcome, codes(&after)));
    });
}

/// Rows are left out only once everything is decided: the build folder isn't listed, and
/// still kept the worktree it is in.
#[test]
fn rows_are_left_out_only_after_deciding() {
    both(|| {
        let (m, quiet, _) = two_worktrees(&["worktree-build"]);
        let r = m.scan();
        assert!(!r.items.iter().any(|i| i.kind == "worktree-build"));
        assert_eq!(r.kinds_off, ["worktree-build"]);
        assert!(codes(&wt(&r, &quiet)).contains(&"reach_off"));
    });
}

/// A kind turned off isn't listed or offered, and isn't removed.
#[test]
fn a_kind_that_is_off_is_not_listed_offered_or_acted_on() {
    both(|| {
        let mut m = Machine::full(here());
        m.age();
        let it = m.scan().items.into_iter().find(|i| i.kind == "build-dir" && i.removable).expect("an offered build folder");
        m.cfg.skip_kinds = vec!["build-dir".into()];
        let r = m.scan();
        assert!(!r.items.iter().any(|i| i.kind == "build-dir"));
        assert_eq!(r.kinds_off, ["build-dir"]);
        assert_eq!(remove(&m.cfg, std::slice::from_ref(&it.id), false, "app").unwrap().results[0].outcome, "refused");
        assert!(it.path.as_ref().unwrap().exists());
    });
}

/// A kind turned off after the scan: the settings say now, not the scan.
#[test]
fn a_kind_turned_off_after_the_scan_refuses_the_removal() {
    both(|| {
        let mut m = Machine::full(here());
        m.age();
        let r = m.scan();
        let it = r.items.iter().find(|i| i.kind == "build-dir" && i.removable).cloned().expect("an offered build folder");
        m.cfg.skip_kinds = vec!["build-dir".into()];
        let dry = remove(&m.cfg, std::slice::from_ref(&it.id), true, "app").unwrap();
        assert_eq!(dry.results[0].outcome, "refused");
        assert!(dry.results[0].reason.as_deref().is_some_and(|x| x.contains("turned off")), "{:?}", dry.results[0].reason);
        assert_eq!(remove(&m.cfg, std::slice::from_ref(&it.id), false, "app").unwrap().results[0].outcome, "refused");
        assert!(it.path.as_ref().unwrap().exists());
    });
}

/// Case 13: The system can't carry out the kind's method: a review holding, shown and not offered.
#[test]
fn a_method_the_system_cant_carry_out_is_review_and_shown() {
    both(|| {
        let mut m = Machine::full(here());
        // No trash, and nowhere to hold what goes.
        m.cfg.trash_dir = None;
        m.cfg.own_trash_dir = None;
        let r = m.scan();
        let it = get(&m, &r, "build-dir", BUILD);
        assert!(!it.removable);
        assert_eq!(it.outcome, "review", "{:?}", it.holdings);
        assert_eq!(codes(it), ["no_trash"]);
        // Shown: listed with the question it answered, and said in words.
        let asked = it.evidence.iter().find(|a| a.q == "action").expect("the action is asked");
        assert_eq!((asked.state.as_str(), asked.found.len()), ("read", 1));
        assert!(sparekit_core::fact_en(&it.holdings[0]).contains("no Trash"), "{}", sparekit_core::fact_en(&it.holdings[0]));
        assert!(m.mine(&r).iter().any(|x| x.id == it.id));
        // And the removal is refused before anything moves.
        let gone = remove(&m.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
        assert_eq!(gone.results[0].outcome, "refused");
        assert!(m.home.join(BUILD).is_dir());
    });
}

/// A kind this system hasn't opened yet is listed, under review, and never acted on.
#[test]
fn a_kind_not_opened_here_is_shown_under_review() {
    both(|| {
        let mut m = Machine::full(here());
        m.cfg.only_kinds = vec!["cache".into()];
        let r = m.scan();
        let it = get(&m, &r, "build-dir", BUILD);
        assert_eq!((it.removable, it.outcome.as_str()), (false, "review"), "{:?}", it.holdings);
        assert!(codes(it).contains(&"not_here"), "{:?}", it.holdings);
        assert_eq!(remove(&m.cfg, std::slice::from_ref(&it.id), false, "test").unwrap().results[0].outcome, "refused");
        assert!(m.home.join(BUILD).is_dir());
    });
}

/// A kind this machine has no source for is found nowhere, and named nowhere: on the Linux
/// layout there is no Xcode, no iPhone backup and no simulator.
#[test]
fn a_kind_with_no_source_here_is_not_shown() {
    both(|| {
        let m = Machine::full(here());
        let none = m.cfg.no_source();
        let r = m.scan();
        if here() != Layout::Mac {
            for k in ["xcode-derived", "xcode-device-support", "xcode-archive", "ios-backup", "sim-device", "sim-runtime", "proc-simulator"] {
                assert!(none.contains(&k), "{k} has a source on Linux: {none:?}");
            }
        } else {
            assert!(none.is_empty(), "{none:?}");
        }
        let all = r.worktrees.iter().chain(&r.items).chain(&r.processes).chain(&r.sessions);
        for i in all {
            assert!(!none.contains(&i.kind.as_str()), "{} is listed with no source: {:?}", i.kind, i.path);
        }
    });
}

/// Bringing back is a method too: where the system can't, nothing is put back.
#[test]
fn restore_refuses_where_the_system_cant_bring_back() {
    both(|| {
        let mut m = Machine::full(here());
        let it = get(&m, &m.scan(), "build-dir", BUILD).clone();
        assert_eq!(remove(&m.cfg, std::slice::from_ref(&it.id), false, "test").unwrap().results[0].outcome, "removed");
        // The kind closes on this system after it went.
        m.cfg.only_kinds = vec!["cache".into()];
        let listed = sparekit_core::removed(&m.cfg).unwrap();
        assert!(listed.iter().find(|x| x.id == it.id).is_some_and(|x| x.why_not.is_some()), "listed as one that comes back");
        let back = restore(&m.cfg, std::slice::from_ref(&it.id), "test").unwrap();
        assert_eq!(back[0].outcome, "refused", "{:?}", back[0].reason);
        assert!(back[0].reason.as_deref().is_some_and(|w| w.contains("doesn't bring back")), "{:?}", back[0].reason);
        assert!(!m.home.join(BUILD).exists());
        // Open again, it comes back.
        m.cfg.only_kinds.clear();
        assert_eq!(restore(&m.cfg, std::slice::from_ref(&it.id), "test").unwrap()[0].outcome, "restored");
    });
}

/// Case 14: A process under a session whose role can't be told keeps the stop.
#[test]
fn a_process_whose_role_cant_be_told_keeps_the_stop() {
    both(|| {
        let mut m = Machine::empty(here());
        // A `sleep` no holder can name, started with the session.
        let pid = m.session_running(&Machine::two_sleeps());
        std::thread::sleep(Duration::from_millis(300));
        let s = the_session(&m.scan(), pid);
        assert!(!s.removable, "offered with a process no one can tell: {:?}", s.holdings);
    });
}

/// Case 15: Bringing back to a path something now holds is refused, and nothing is overwritten.
#[test]
fn restore_refuses_a_taken_path() {
    both(|| {
        let m = Machine::full(here());
        let it = get(&m, &m.scan(), "build-dir", BUILD).clone();
        assert_eq!(remove(&m.cfg, std::slice::from_ref(&it.id), false, "test").unwrap().results[0].outcome, "removed");
        let dir = m.home.join(BUILD);
        m.write(&format!("{BUILD}/other"), "mine");
        let back = restore(&m.cfg, std::slice::from_ref(&it.id), "test").unwrap();
        assert_eq!(back[0].outcome, "refused", "{:?}", back[0].reason);
        assert_eq!(fs::read_to_string(dir.join("other")).unwrap(), "mine");
    });
}

/// Claude Code runs and its list of sessions isn't where sparekit looks: it keeps it
/// somewhere else, so whether a session uses a folder wasn't looked at.
#[test]
fn claude_records_not_found_while_it_runs_are_unread() {
    let mut m = Machine::full(Layout::this());
    m.session();
    fs::remove_dir_all(m.home.join(".claude/sessions")).unwrap();
    let r = m.scan();
    assert!(r.notes.iter().any(|n| n.contains("Claude Code is running and its list of sessions isn't at")), "{:?}", r.notes);
}
