use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A process whose working directory is inside a worktree.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Proc {
    pub pid: i32,
    pub command: String,
    /// The Claude Code session name, when the process is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// desktop-session (the Claude desktop app's launcher), claude-session, or process.
    #[serde(default)]
    pub kind: String,
    /// The program whose session it is, when its record says.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
}

/// What only an agent's session has. The rest is its `Resource`'s, of kind `proc-session`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SessionParts {
    pub agent: String,
    pub pid: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// How many processes its memory is made of: the session's and everything it started.
    pub processes: usize,
    /// The largest things it started and that still run (a dev server, a test run), by memory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub running: Vec<String>,
    pub elapsed_secs: u64,
    /// How long it has been doing nothing, by its own record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_secs: Option<u64>,
}

/// What a resource's action reaches: every process a stop ends, every resource inside a
/// folder that goes with it. An approval covers all of it, and all of it is gathered again
/// right before the action.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Reach {
    /// The processes a stop ends, the one it is asked of first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processes: Vec<Reached>,
    /// The resources found inside a folder, by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inside: Vec<String>,
}

/// One process a stop ends: by its pid and start time, so one that replaced it is another.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Reached {
    pub pid: i32,
    pub start: String,
    /// `session` for the one asked; under it `own` (what it runs for itself, told by name),
    /// `asked` (something it was asked to run) or `unknown`.
    pub role: String,
    /// Its program, as shown.
    pub name: String,
}

/// A running agent session is a resource: a `Resource` of kind `proc-session`, with its parts.
/// Only a person can stop it, in the app or on the page: no agent and no command can.
pub type AgentSession = Resource;

/// One agent, app or session with a claim on a folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct User {
    /// Cursor, Codex, Claude Code, Terminal…; empty when the process has no known app above it.
    pub who: String,
    /// process, session or thread.
    pub what: String,
    /// working (a process is in the folder now), open (a session record active today),
    /// quiet (an open record, no process, not active today) or finished (archived).
    pub state: String,
    /// The command, or the session's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    /// Days since the session was last active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    /// How many more processes of the same app are in the folder, beyond this one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Why a worktree counts as held by an agent session even though no process is in it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Hold {
    /// `claude-desktop` (a lease in the app's own registry), `codex`, `antigravity` or `cursor`
    /// (an open conversation there works in it) or `recent` (the fallback rule).
    pub by: String,
    pub detail: String,
    /// The session's title (claude-desktop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Days since the session was last active (claude-desktop) or the worktree was touched (recent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    /// A session holds it in its holder's registry, rather than a conversation open in it.
    #[serde(skip)]
    pub lease: bool,
}

/// One part of a worktree's size, and what it costs to get it back after removal.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    /// A build folder's name (node_modules, target, …), or "other files".
    pub name: String,
    pub bytes: u64,
    /// How it comes back, in plain words.
    pub comes_back: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
/// What only a worktree has: its git and its sessions. The rest is its `Resource`'s.
pub struct WorktreeParts {
    /// The main worktree of the repo this one belongs to.
    pub repo: PathBuf,
    /// Who made it, as far as sparekit can tell: claude-desktop, claude, cursor, codex,
    /// antigravity, git.
    pub source: String,
    pub branch: Option<String>,
    pub head: String,
    pub detached: bool,
    /// The ref "merged" was judged against, e.g. `main` or `origin/main`.
    pub default_branch: Option<String>,
    /// None when there was nothing to compare with.
    pub merged: Option<bool>,
    /// ancestor, cherry-picked, squash or empty-diff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_how: Option<String>,
    /// Commits on HEAD that aren't on the default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    /// Changed or untracked entries (`git status --porcelain`); None when it couldn't be read.
    pub dirty: Option<u32>,
    pub in_use: Vec<Proc>,
    /// True when processes couldn't be checked: then nothing is removable.
    #[serde(default)]
    pub in_use_unknown: bool,
    pub held: Option<Hold>,
    /// The Claude desktop app's lease on it: open, archived or missing (session not found).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<String>,
    pub locked: Option<String>,
    /// Latest of: worktree folder, its index, HEAD and HEAD reflog (unix seconds).
    pub last_touched: Option<u64>,
    /// What the size is made of, largest first.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Git-ignored files that aren't build output (`.env`, local settings): `git worktree
    /// remove` deletes them too, and no build brings them back.
    #[serde(default)]
    pub ignored_other: Vec<String>,
    /// Their allocated size; None when it is over the copy limit or couldn't be measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored_bytes: Option<u64>,
    /// sparekit copies them out before removing, and `sparekit restore` puts them back.
    /// False with a non-empty `ignored_other` means they are too large, and the worktree is kept.
    #[serde(default)]
    pub keeps_copy: bool,
    /// Finished packages in its build folders (installers, store uploads, archives). Looked
    /// for only when nothing else keeps the worktree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_files: Vec<String>,
    /// Part of its build folders couldn't be read, so they may hold one.
    #[serde(default)]
    pub release_files_unknown: bool,
    /// What keeps it because sparekit couldn't check something, or because the user's
    /// settings say so. As data, so a page can say it in any language.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_by: Vec<Fact>,
    /// What's worth knowing even when it is removable.
    pub notes: Vec<String>,
}
/// A worktree is a resource like any other: a `Resource` of kind `worktree`, with its parts.
pub type Worktree = Resource;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Totals {
    pub count: usize,
    pub removable_count: usize,
    pub removable_bytes: u64,
    /// The least that removing all of them gives back; None when it wasn't measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removable_frees_bytes: Option<u64>,
    pub blocked_count: usize,
    pub blocked_bytes: u64,
    /// How many of everything (processes included) got each of the four answers.
    #[serde(default)]
    pub outcomes: BTreeMap<String, usize>,
}

/// Raised whenever a reader of an older report would get a newer one wrong.
pub const REPORT_VERSION: u32 = 10;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScanReport {
    /// `REPORT_VERSION` of the sparekit that wrote it. Another one's isn't read.
    pub version: u32,
    /// `util::machine()` where it was made. Nothing is removed or stopped by a scan of
    /// another computer, or of one that couldn't be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    pub scanned_at: u64,
    pub scanned_at_iso: String,
    pub roots: Vec<PathBuf>,
    pub recent_days: u32,
    /// Git-ignored files that aren't build output are copied out up to this size.
    #[serde(default)]
    pub save_limit_bytes: u64,
    pub worktrees: Vec<Worktree>,
    /// Simulators, emulators, their images and runtimes, and VMs.
    #[serde(default)]
    pub items: Vec<Resource>,
    /// Forgotten processes. Not disk space, so outside the totals.
    #[serde(default)]
    pub processes: Vec<Resource>,
    /// Agent sessions that are running, with the memory each holds. Shown, never stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<AgentSession>,
    pub totals: Totals,
    /// What was searched and which records were read, in plain words.
    #[serde(default)]
    pub sources: Vec<String>,
    /// The same, as data, so a page can say it in any language.
    #[serde(default)]
    pub scope: Scope,
    pub notes: Vec<String>,
    /// Worktree records whose folders are gone.
    #[serde(default)]
    pub prunable: usize,
    /// Time Machine's local snapshots: they hold the space of files deleted since.
    #[serde(default)]
    pub local_snapshots: usize,
    /// Notes with no structured form (a skipped root, a git error), in English.
    #[serde(default)]
    pub other_notes: Vec<String>,
    /// Every threshold this scan decided by, with its default and whether the user changed it.
    #[serde(default)]
    pub rules: Vec<crate::settings::Rule>,
    /// Paths the user's settings always keep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<PathBuf>,
    /// Parts of the scan the user's settings turn off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// Kinds the user's settings turn off: found and checked, not listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds_off: Vec<String>,
    /// More names of local files, from the user's settings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<String>,
    /// Where the user's settings are read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_file: Option<PathBuf>,
    /// How each provider, check and holder did in this scan, and what the platform can do.
    #[serde(default)]
    pub modules: crate::modules::Modules,
    /// Why the settings file couldn't be read; while set, nothing is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentDir {
    pub name: String,
    pub path: PathBuf,
    pub found: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DesktopRegistry {
    /// read, absent, unreadable, unknown-version or off.
    pub state: String,
    pub path: Option<PathBuf>,
    pub leased: usize,
    pub open: usize,
}

/// An agent's list of conversations: which folder each one works in, and whether it is
/// archived. One per agent whose list sparekit knows how to read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatRecord {
    /// The agent's id: codex, antigravity, cursor.
    pub agent: String,
    /// The agent's name as people know it.
    #[serde(default)]
    pub name: String,
    /// read, absent, unreadable or off.
    pub state: String,
    pub path: Option<PathBuf>,
    pub threads: usize,
    pub open: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scope {
    pub roots: Vec<PathBuf>,
    pub agent_dirs: Vec<AgentDir>,
    pub desktop: DesktopRegistry,
    /// A list and not a field per agent: another agent is another entry, and the report
    /// keeps its shape.
    #[serde(default)]
    pub chats: Vec<ChatRecord>,
    /// `~/.claude/sessions` and how many sessions are running, when it was read.
    pub claude_sessions_dir: Option<PathBuf>,
    pub claude_sessions_running: usize,
    /// Processes checked with lsof; None when lsof couldn't run.
    pub processes_checked: Option<usize>,
    pub recent_days: u32,
    /// What every provider looked at.
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub processes: ProcScope,
    #[serde(default)]
    pub claims: ClaimScope,
}

/// The answer to one question of a resource's evidence set: how far the checks under it
/// were looked into, and the holdings they found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// changes, processes, sessions, desktop, chat, claims, keep, recent, git, files, other.
    pub q: String,
    /// The agent, for a question that is one agent's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// read, absent (nothing of it on this machine), off (not looked at here, by settings),
    /// skipped (not needed: something else already keeps it) or unread. Only read and absent
    /// are an answer: what wasn't looked at holds.
    pub state: String,
    /// What it found that keeps the worktree. Empty: nothing.
    #[serde(default)]
    pub found: Vec<Fact>,
}

impl Answer {
    /// Read, or nothing to read, and nothing found. A check turned off wasn't looked at.
    pub fn clear(&self) -> bool {
        matches!(self.state.as_str(), "read" | "absent") && self.found.is_empty()
    }
}

/// Claims from tools sparekit doesn't know (`claims`): how many hold now, how many are past
/// their time, and how many files couldn't be read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClaimScope {
    pub dir: PathBuf,
    pub active: usize,
    pub expired: usize,
    pub unread: usize,
}

impl Resource {
    /// Its provider looked into `qs`: an answer, with or without a holding.
    pub fn looked_at(&mut self, qs: &[&str]) {
        for q in qs {
            if !self.looked.iter().any(|l| l == q) {
                self.looked.push((*q).to_string());
            }
        }
    }

    /// Why it is kept, in English.
    pub fn why(&self) -> Vec<String> {
        self.holdings.iter().map(crate::items::fact_en).collect()
    }
}

impl Scope {
    pub fn chat(&self, agent: &str) -> Option<&ChatRecord> {
        self.chats.iter().find(|c| c.agent == agent)
    }
}

/// One sentence, as data: a code the page and the CLI turn into words, and its values.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Fact {
    pub code: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
    /// For a holding: its type, as the check that found it declares it (`use`, `value`,
    /// `unknown`, `review`). Empty for a note.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub ty: String,
}

impl Fact {
    pub fn new(code: &str, args: &[(&str, String)]) -> Self {
        Self {
            code: code.into(),
            args: args.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            ty: String::new(),
        }
    }
}

/// One resource, whatever its kind: a folder, a simulator, a process, a worktree, a session.
/// What every kind has is here; what only one has is in its parts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resource {
    /// Every question its kind's action asks before it may go, each with its source's state
    /// and what it found. It may go only when all were read and found nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Answer>,
    /// Its users: everyone who works in it (for build output, in its checkout) or has it on record, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<User>,
    /// candidate, protected, missing (sparekit couldn't check something) or review.
    #[serde(default)]
    pub outcome: String,
    /// Why it stays, in one word (`outcome::STAYS`); None when it can go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
    /// In how many days it can go if nobody touches it, when only recent use keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_in_days: Option<u32>,
    /// The repo it belongs to, when it belongs to one: build output and processes. A
    /// worktree's project is its `repo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<PathBuf>,
    pub id: String,
    /// `sim-device`, `ai-model`, `proc-dev`…: `kind_en` has them all.
    pub kind: String,
    pub name: String,
    /// The simulator's UDID, the runtime's identifier, the AVD's name, the image's SDK
    /// package, or the VM's tool and instance.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub size_bytes: Option<u64>,
    /// When the size was measured (unix seconds). What stays keeps its size for some hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sized_at: Option<u64>,
    /// The least that removing it gives back: blocks shared with files elsewhere (hard
    /// links, APFS clones) don't count. Measured only for what can be removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frees_bytes: Option<u64>,
    /// What it holds in RAM now, with everything it started: what ending it gives back.
    /// Processes and sessions only. At most: pages shared with other programs count too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_bytes: Option<u64>,
    /// The rest of its memory, which macOS compressed or put in swap. Ending it shrinks
    /// those, and gives back no RAM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap_bytes: Option<u64>,
    /// Processes: processor time used so far, with everything under it, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_secs: Option<f64>,
    /// Unix seconds. For a process, when it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<u64>,
    pub removable: bool,
    /// Why it's kept. Empty when it is removable.
    pub holdings: Vec<Fact>,
    /// What removing it loses.
    pub loses: Vec<Fact>,
    /// How it comes back.
    pub comes_back: Fact,
    /// What can't come back once it went: its kind's words (`gone_nothing` when all of it does).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Fact>,
    /// What its action frees: `disk`, or `memory` for what is stopped. By its kind's action.
    #[serde(default)]
    pub frees: String,
    /// The questions of its kind its provider looked into, whether it found something or
    /// not. One it declared and didn't look into is unknown: what wasn't looked at holds.
    /// Made again by every look, so never saved.
    #[serde(skip)]
    pub looked: Vec<String>,
    /// What its action reaches, besides itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<Reach>,
    /// What else is worth knowing.
    #[serde(default)]
    pub facts: Vec<Fact>,
    /// How sparekit removes or stops it.
    #[serde(default)]
    pub method: Method,
    /// What must be unchanged at removal time (last use, state). Compared on recheck.
    #[serde(default)]
    pub fingerprint: String,
    /// The id of the worktree this build folder is in: its size is part of that worktree's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_worktree: Option<String>,
    /// Other files removal takes with it (an AVD's `.ini` beside its folder).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_paths: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// A worktree's own: its git and its sessions.
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<Box<WorktreeParts>>,
    /// An agent session's own.
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionParts>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProcScope {
    /// read, unreadable or off.
    pub state: String,
    pub checked: usize,
    pub network_checked: bool,
    pub services_checked: bool,
    pub min_hours: u64,
    pub memory_bytes: u64,
    pub swap_used_bytes: u64,
}

/// One thing a provider looked at, said once for every surface: the page words it by
/// `code` with `args`, the CLI and MCP by `en`. A new provider adds sources, not fields.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    /// The provider that looked.
    pub by: String,
    /// The kind of item it is about: the page shows it beside those items.
    pub kind: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
    pub en: String,
}

impl Source {
    pub fn new(by: &str, kind: &str, code: &str, args: &[(&str, String)], en: String) -> Self {
        let args = args.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        Self { by: by.into(), kind: kind.into(), code: code.into(), args, en }
    }
}

impl Resource {
    /// A worktree's own parts. Every worktree is made with them (`classify`): asking another
    /// kind for them is a bug, and stops the program before anything is removed.
    pub fn wt(&self) -> &WorktreeParts {
        self.worktree.as_deref().expect("only a worktree has a worktree's parts")
    }
    pub fn wt_mut(&mut self) -> &mut WorktreeParts {
        self.worktree.as_deref_mut().expect("only a worktree has a worktree's parts")
    }
    /// A worktree with these parts and nothing else known about it yet.
    pub fn new_worktree(parts: WorktreeParts) -> Resource {
        Resource { kind: "worktree".into(), method: Method::Worktree, worktree: Some(Box::new(parts)), ..Default::default() }
    }
    /// An agent session's own parts, as `wt` is a worktree's.
    pub fn ses(&self) -> &SessionParts {
        self.session.as_ref().expect("only a session has a session's parts")
    }
    pub fn ses_mut(&mut self) -> &mut SessionParts {
        self.session.as_mut().expect("only a session has a session's parts")
    }
    /// Where it is on disk; empty for what has no place there.
    pub fn dir(&self) -> &std::path::Path {
        self.path.as_deref().unwrap_or(std::path::Path::new(""))
    }

    /// The thing the scan showed, not only something with its id.
    pub fn same(&self, old: &Resource) -> bool {
        self.id == old.id && self.kind == old.kind && self.key == old.key && self.path == old.path
    }
}

/// How sparekit removes or stops something. The list is closed: each one is code of the
/// engine, nothing outside it adds one, and a report that names another isn't read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    /// Shown only: sparekit doesn't remove it.
    #[default]
    None,
    Trash,
    SimctlDelete,
    SimctlRuntimeDelete,
    RustupUninstall,
    /// For a process: asked to end.
    Terminate,
    SimctlShutdown,
    /// For a worktree: the core's transaction. Copy out the ignored files git doesn't keep,
    /// write the intent, `git worktree remove`, check what happened (`remove.rs`).
    Worktree,
}

impl Method {
    pub const ALL: [Method; 8] = [
        Method::None,
        Method::Trash,
        Method::SimctlDelete,
        Method::SimctlRuntimeDelete,
        Method::RustupUninstall,
        Method::Terminate,
        Method::SimctlShutdown,
        Method::Worktree,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Method::None => "none",
            Method::Trash => "trash",
            Method::SimctlDelete => "simctl-delete",
            Method::SimctlRuntimeDelete => "simctl-runtime-delete",
            Method::RustupUninstall => "rustup-uninstall",
            Method::Terminate => "terminate",
            Method::SimctlShutdown => "simctl-shutdown",
            Method::Worktree => "worktree",
        }
    }
}

impl PartialEq<&str> for Method {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

#[cfg(test)]
mod method_tests {
    use super::*;

    /// The name in the report is the name in the code, and a name that isn't one of them
    /// is refused, not passed on.
    #[test]
    fn a_report_names_only_methods_the_engine_has() {
        for m in Method::ALL {
            let text = serde_json::to_string(&m).unwrap();
            assert_eq!(text, format!("\"{}\"", m.as_str()));
            assert_eq!(serde_json::from_str::<Method>(&text).unwrap(), m);
        }
        assert!(serde_json::from_str::<Method>("\"shell\"").is_err());
        assert!(serde_json::from_str::<Resource>(r#"{"id":"a","kind":"k","name":"n","key":"k","method":"rm"}"#).is_err());
    }
}
