//! Several agents on one worktree, records that disagree, and records read badly: the cases
//! of the review of 2026-12-18. Each one scans only, and builds its own repos and its own
//! made-up agent records in a temp dir. Nothing real is touched.

use sparekit_core::{scan, Config, Item, ScanReport};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    root: PathBuf,
    cfg: Config,
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Set mtimes to 2020, so the recency rules see them as old.
fn age(paths: &[PathBuf]) {
    for p in paths {
        let out = Command::new("touch")
            .args(["-h", "-t", "202001010000"])
            .arg(p)
            .output()
            .unwrap();
        assert!(out.status.success());
    }
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let root = base.join("root");
    for d in [
        "root",
        "trash",
        "xcode/DerivedData",
        "xcode/iOS DeviceSupport",
        "caches/npm",
    ] {
        fs::create_dir_all(base.join(d)).unwrap();
    }
    fs::write(base.join("caches/npm/blob"), vec![1u8; 4096]).unwrap();
    let mut cfg = Config::isolated(base.join("state"));
    cfg.caches = true;
    cfg.xcode_dir = Some(base.join("xcode"));
    cfg.trash_dir = Some(base.join("trash"));
    cfg.min_build_bytes = 1;
    cfg.recent_days = 7;
    cfg.tool_days = 7;
    cfg.cache_dirs = vec![(
        "npm".into(),
        base.join("caches/npm"),
        "npm cache clean --force".into(),
    )];
    Fx {
        _tmp: tmp,
        base,
        root,
        cfg,
    }
}

impl Fx {
    /// A repo with an ignored `node_modules` holding one file.
    fn repo(&self, name: &str) -> PathBuf {
        let r = self.root.join(name);
        fs::create_dir_all(r.join("node_modules/pkg")).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        fs::write(r.join(".gitignore"), "node_modules/\n").unwrap();
        fs::write(r.join("README"), "hi\n").unwrap();
        git(&r, &["add", "."]);
        git(&r, &["commit", "-qm", "init"]);
        fs::write(r.join("node_modules/pkg/index.js"), vec![b'x'; 8192]).unwrap();
        r
    }
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, std::slice::from_ref(&self.root)).expect("scan")
    }
}

fn codes(i: &Item) -> Vec<&str> {
    i.blockers.iter().map(|f| f.code.as_str()).collect()
}

// ---------- Build folders inside worktrees ----------

impl Fx {
    /// A worktree of `repo` with an uncommitted file and an ignored `node_modules`, all old.
    fn worktree(&self, repo: &Path, name: &str) -> PathBuf {
        let w = repo.join(".claude/worktrees").join(name);
        git(
            repo,
            &["worktree", "add", "-q", "-b", name, w.to_str().unwrap()],
        );
        for d in ["node_modules/pkg", "app/node_modules/pkg"] {
            fs::create_dir_all(w.join(d)).unwrap();
            fs::write(w.join(d).join("index.js"), vec![b'x'; 8192]).unwrap();
        }
        fs::write(w.join("draft.txt"), "unsaved\n").unwrap();
        self.age_worktree(repo, &w);
        w
    }
    fn age_worktree(&self, repo: &Path, w: &Path) {
        let g = repo.join(".git/worktrees").join(w.file_name().unwrap());
        // Every entry of its reflog becomes one from 2020.
        let log = fs::read_to_string(g.join("logs/HEAD")).unwrap();
        let old: String = log
            .lines()
            .map(|l| {
                let (who, msg) = l.split_once('\t').unwrap_or((l, ""));
                let mut f: Vec<&str> = who.split(' ').collect();
                let n = f.len();
                f[n - 2] = "1577836800";
                format!("{}\t{msg}\n", f.join(" "))
            })
            .collect();
        fs::write(g.join("logs/HEAD"), old).unwrap();
        age(&[g.join("index"), g.join("HEAD"), g.join("logs/HEAD")]);
        let out = Command::new("find")
            .arg(w)
            .args(["-exec", "touch", "-h", "-t", "202001010000", "{}", "+"])
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    /// The Claude desktop app's records: an open session, last active at `ms`, leases `w`.
    fn lease(&mut self, w: &Path, ms: Option<u64>) {
        let d = self.base.join("claude");
        let s = d.join("claude-code-sessions/a/b");
        fs::create_dir_all(&s).unwrap();
        let reg = serde_json::json!({"schemaVersion": 2, "worktrees": {"x": {"path": w, "leasedBy": "local_1"}}});
        fs::write(d.join("git-worktrees.json"), reg.to_string()).unwrap();
        let mut v = serde_json::json!({"title": "quiet one", "isArchived": false});
        if let Some(ms) = ms {
            v["lastActivityAt"] = ms.into();
        }
        fs::write(s.join("local_1.json"), v.to_string()).unwrap();
        self.cfg.claude_desktop_dir = Some(d);
    }
}

const WB: &str = "worktree-build";

fn codex_db(dir: &Path, rows: &[(&Path, &str, i64)]) {
    fs::create_dir_all(dir).unwrap();
    let mut sql = String::from(
        "create table threads (id text primary key, cwd text not null, title text not null, \
         updated_at integer not null, archived integer not null default 0);",
    );
    for (i, (cwd, title, archived)) in rows.iter().enumerate() {
        sql.push_str(&format!(
            "insert into threads values ('t{i}', '{}', '{title}', strftime('%s','now'), {archived});",
            cwd.display().to_string().replace("'","''")
        ));
    }
    let out = Command::new("sqlite3")
        .arg(dir.join("state_5.sqlite"))
        .arg(sql)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn antigravity_db(dir: &Path, rows: &[(&str, &str, &str, i64)]) {
    fs::create_dir_all(dir).unwrap();
    let mut sql = String::from(
        "create table conversation_summaries (conversation_id text, title text, last_modified_time datetime, workspace_uris text);\
         create virtual table conversations_fts using fts5(conversation_id unindexed, archived unindexed, title);",
    );
    for (id, dirs, title, archived) in rows {
        sql.push_str(&format!(
            "insert into conversation_summaries values ('{id}', '{title}', strftime('%Y-%m-%d %H:%M:%S','now') || '.5+00:00', '{dirs}');\
             insert into conversations_fts values ('{id}', {archived}, '{title}');"
        ));
    }
    let out = Command::new("sqlite3")
        .arg(dir.join("conversation_summaries.db"))
        .arg(sql)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn old() -> (Fx, PathBuf) {
    let f = fx();
    let p = f.repo("sample");
    let w = f.worktree(&p, "old");
    (f, w)
}
fn state(f: &Fx, w: &Path, label: &str) -> (bool, bool) {
    let r = f.scan();
    let wt = r.worktrees.iter().find(|t| t.path == w).unwrap();
    let build = r
        .items
        .iter()
        .find(|t| t.kind == WB && t.path.as_deref() == Some(w.join("node_modules").as_path()));
    if ["A:", "B:", "C:", "F:"].contains(&&label[..2]) {
        assert!(build.is_some(), "fixture must identify build output");
    }
    assert!(w.join("node_modules/pkg/index.js").exists());
    let scope = serde_json::to_value(&r.scope).unwrap();
    let observation = |name: &str| {
        let row = scope.get(name).or_else(|| {
            scope
                .get("chats")?
                .as_array()?
                .iter()
                .find(|x| x.get("agent").and_then(|v| v.as_str()) == Some(name))
        });
        let state = row.and_then(|v| v.get("state")?.as_str()).unwrap_or("-");
        let open = row
            .and_then(|v| v.get("open")?.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".to_owned());
        format!("{state} open {open}")
    };
    println!("{label}: worktree={}, held_by={:?}, WT_reasons={:?}, build={:?}, build_reasons={:?}, codex={}, antigravity={}",
        wt.removable,wt.held.as_ref().map(|h|&h.by),wt.blockers,build.map(|x|x.removable),build.map(codes),observation("codex"),observation("antigravity"));
    (wt.removable, build.is_some_and(|x| x.removable))
}
#[test]
#[ignore = "kept by a commit that follows"]
fn newer_codex_and_quiet_claude() {
    let (mut f, w) = old();
    let cd = f.base.join("codex");
    codex_db(&cd, &[(&w, "right now", 0)]);
    f.cfg.codex_dir = Some(cd);
    let control = state(&f, &w, "A: Recent Codex alone");
    f.lease(&w, Some(1_577_836_800_000));
    let both = state(&f, &w, "B: Plus quiet Claude");
    assert!(
        !control.1 && !both.1,
        "Adding a lease cannot make a recent session less protected"
    );
}
#[test]
#[ignore = "kept by a commit that follows"]
fn unreadable_codex() {
    let (mut f, w) = old();
    let cd = f.base.join("codex");
    fs::create_dir_all(&cd).unwrap();
    fs::write(cd.join("state_5.sqlite"), "not SQLite").unwrap();
    f.cfg.codex_dir = Some(cd);
    let s = state(&f, &w, "C: Unreadable Codex");
    assert!(
        !s.0 && !s.1,
        "Session state unknown should keep builds as well"
    );
}
#[test]
#[ignore = "kept by a commit that follows"]
fn conflicting_antigravity() {
    let (mut f, w) = old();
    fs::remove_file(w.join("draft.txt")).unwrap();
    f.age_worktree(&f.root.join("sample"), &w);
    let gem = f.base.join("gemini");
    let uri = format!(
        r#"["file://{}"]"#,
        w.display().to_string().replace("'", "''")
    );
    antigravity_db(
        &gem.join("antigravity-cli"),
        &[("abc", &uri, "Active in CLI", 0)],
    );
    f.cfg.antigravity_dir = Some(gem.clone());
    let control = state(&f, &w, "D: Live CLI only");
    antigravity_db(
        &gem.join("antigravity"),
        &[("abc", &uri, "Old in editor", 1)],
    );
    let out = Command::new("sqlite3")
        .arg(gem.join("antigravity/conversation_summaries.db"))
        .arg("update conversation_summaries set last_modified_time='2020-01-01 01:00:00.5+00:00'")
        .output()
        .unwrap();
    assert!(out.status.success());
    let both = state(&f, &w, "E: Also archived in older source");
    assert!(
        !control.0 && !both.0,
        "Contradiction should not release the worktree"
    );
}
#[test]
#[ignore = "kept by a commit that follows"]
fn codex_unknown_time_and_quiet_session() {
    let (mut f, w) = old();
    let cd = f.base.join("codex");
    codex_db(&cd, &[(&w, "unknown", 0), (&w, "quiet", 0)]);
    let out=Command::new("sqlite3").arg(cd.join("state_5.sqlite")).arg("update threads set updated_at=case title when 'unknown' then 'unknown' else 1577836800 end;").output().unwrap();
    assert!(out.status.success());
    f.cfg.codex_dir = Some(cd);
    let both = state(&f, &w, "F: unknown timestamp with quiet session");
    assert!(!both.1);
}
#[test]
fn codex_committed_wal() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let (mut f, w) = old();
    fs::remove_file(w.join("draft.txt")).unwrap();
    f.age_worktree(&f.root.join("sample"), &w);
    let d = f.base.join("codex");
    fs::create_dir(&d).unwrap();
    let db = d.join("state_5.sqlite");
    f.cfg.codex_dir = Some(d);
    assert_ne!(
        std::env::var("USER").as_deref(),
        Ok("root"),
        "run without elevated permissions"
    );
    let script = r#"import sqlite3,sys,pathlib
p=pathlib.Path(sys.argv[1]); c=sqlite3.connect(p)
c.execute('pragma journal_mode=wal'); c.execute('pragma wal_autocheckpoint=0')
c.execute('create table threads (id text primary key, cwd text not null, title text not null, updated_at integer not null, archived integer not null default 0)')
c.commit();c.execute('pragma wal_checkpoint(truncate)')
c.execute("insert into threads values ('t',?, 'ongoing', strftime('%s','now'),0)",(sys.argv[2],))
c.commit()
print('ready',flush=True)
sys.stdin.readline()
s=pathlib.Path(str(p)+'-shm')
mode=s.stat().st_mode
try:
 s.chmod(0)
 print('changed',flush=True)
 sys.stdin.readline()
finally:
 s.chmod(mode)
 c.close()
"#;
    let mut h = Command::new("python3")
        .args(["-c", script])
        .arg(db)
        .arg(&w)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(h.stdout.take().unwrap()).lines();
    assert_eq!(out.next().unwrap().unwrap(), "ready");
    let control = state(&f, &w, "G: Codex committed in WAL");
    h.stdin.as_mut().unwrap().write_all(b"test\n").unwrap();
    assert_eq!(out.next().unwrap().unwrap(), "changed");
    let broken = state(&f, &w, "H: same data, unreadable SHM");
    drop(h.stdin.take());
    assert!(h.wait().unwrap().success());
    let normal = state(&f, &w, "I: same data, checkpointed");
    assert!(!control.0 && !broken.0 && !normal.0);
}

#[test]
#[ignore = "kept by a commit that follows"]
fn antigravity_equal_instants_with_different_offsets() {
    let (mut f, w) = old();
    let home = f.base.join("gemini");
    let dir = home.join("antigravity");
    let uri = format!(
        r#"["file://{}"]"#,
        w.display().to_string().replace("'", "''")
    );
    antigravity_db(&dir, &[("stamp", &uri, "recent", 0)]);
    f.cfg.antigravity_dir = Some(home);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let at = now - (7 * 24 - 1) * 3600;
    let mut results = Vec::new();
    for (shift, zone, label) in [
        (0, "+00:00", "J: 167h in UTC"),
        (-4, "-04:00", "K: 167h in UTC minus four"),
    ] {
        let query = format!("update conversation_summaries set last_modified_time=datetime({at},'unixepoch','{shift} hours') || '.000{zone}'; select strftime('%s', last_modified_time) from conversation_summaries;");
        let status = Command::new("sqlite3")
            .arg(dir.join("conversation_summaries.db"))
            .arg(query)
            .output()
            .unwrap();
        assert!(status.status.success());
        assert_eq!(
            String::from_utf8(status.stdout).unwrap().trim(),
            at.to_string()
        );
        let report = f.scan();
        assert!(report
            .items
            .iter()
            .any(|t| t.kind == WB && t.path.as_deref() == Some(w.join("node_modules").as_path())));
        results.push(state(&f, &w, label));
    }
    assert_eq!(
        results,
        vec![(false, false), (false, false)],
        "same instant, same verdict required"
    );
}
