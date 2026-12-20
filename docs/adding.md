# Adding, taking out, keeping and testing a module

*English · [עברית](he/adding.md)*

A module is a kind, a provider, a check or a holder; a new system is a platform, a part of
the core that is added the same way. For each: how to add it, take it out,
keep it working, test it and document it, with a short whole example. This page follows
[model.md](model.md#9-modules-adding-taking-out-keeping-testing). How the parts fit is in
[architecture.md](architecture.md); every field, in [providers.md](providers.md); the
safety rules, in [design.md](design.md#safety-rules--every-module-keeps-them).

The examples are illustrations in the model's formats, not code that exists. Where the code
doesn't match them yet is in [gaps.md](gaps.md).

## Which one you need

| You want sparekit to… | Add |
|---|---|
| find a new family of resources from a source a provider already reads | **a kind** in that provider |
| find resources that only a new source says exist | **a provider**, with its kinds |
| keep a resource for a reason no check looks at yet | **a check** |
| tell a program's processes, or read its records | **a holder** |
| keep a folder while your own tool works in it, with no code in sparekit | **a claim**: a file, see [providers.md](providers.md#a-claim) |
| run on a system it doesn't run on yet | **a platform**: [below](#a-platform) |

**Adding keeps more; taking away needs the owner** ([model.md](model.md#8-rules)). Adding a
check, a holder or a kind that only shows needs no one's word. Removing or weakening a
check, or letting a kind act, needs the owner's word. None of them decides or acts: the
core does.

## A kind

**Add:** a line in the provider of its source: its action, the checks it chooses, its
words. A new kind only shows until the owner's word.

The example: the Gradle daemon's folders, `~/.gradle/daemon/<version>`. They sit beside the
Gradle distributions the caches provider already finds, so this is a new kind there, not a
new provider. In `caches.rs`:

```rust
Kind {
    id: "gradle-daemon",
    name: "Gradle daemon folder",
    action: Action::Show,                 // only shows, until the owner's word
    checks: &[
        Check::Recent { days: Rule::ToolDays, paths: &["."] },
        Check::ProcessInside,             // a daemon running from it
    ],
    loses: "gradle_daemon",               // the daemon's logs and registry for this version
    comes_back: "cb_gradle_daemon",       // the next build with this version makes it again
}
```

In the provider's `discover`: one resource for each folder under `daemon/`, keyed by its
path, named by its version, with a source for the folder it read. Its `find` already finds
a folder again by its path. The folder comes from `Config`, so tests point it at a temp
dir.

**Words in ten languages:** in each `crates/sparekit-core/src/lang/*.json` (ar, de, en,
es, fr, he, ja, pt, ru, zh): `kind_gradle-daemon` (one), `kinds_gradle-daemon` (the
group), `f_gradle_daemon`, `f_cb_gradle_daemon`, and `s_` for a new source. The tests in
`contract.rs` name every one missing, in every language.

**Let it act:** one line, `action: Action::Show` to `Action::Trash` (or `Vendor`, `Stop`),
with the owner's word. That review is where its checks are judged enough: recent use above
all. Its tests show its resources held by each of them.

**Take out:** the user turns it off with its switch on the page, or its id in `skip_kinds`
([providers.md](providers.md#turning-a-kind-off-skip_kinds)). In code, delete its line;
the tests say what still names it. Its id goes to the core's list of retired ids, which
settings may still name without an error: a setting that turned it off stays valid.

**Keep working:** its words exist in all ten languages, and every check it chooses exists.
The core's tests fail on either.

**Test:** in its provider's tests, in a temp dir they made: a daemon folder is found, and
one used today is held. Add a daemon folder to the made-up machine in `tests/providers.rs`,
and `gradle-daemon` to the kinds that must be found there.

## A provider

**Add:** only for a new source: its kinds, its words, `discover` and `find`. A kind found
from a source a provider already reads is a new kind there, not a new provider.

The example: conda's environments. Only conda's own list, `~/.conda/environments.txt`,
says where they are, and no provider reads it. `crates/sparekit-core/src/conda.rs`:

```rust
//! Conda's environments, from conda's own list. It finds; it decides and acts on nothing.

pub const PROVIDER: Provider = Provider {
    id: "conda",
    kinds: &[Kind {
        id: "conda-env",
        name: "conda environment",
        action: Action::Show,
        checks: &[
            Check::Recent { days: Rule::ToolDays, paths: &["conda-meta"] },
            Check::ProcessInside,
        ],
        loses: "conda_env",
        comes_back: "cb_conda_env",
    }],
    words: &[
        ("conda_env", "the packages installed in this environment"),
        ("cb_conda_env", "`conda env create` from its environment file, if you kept one (a download)"),
    ],
    needs: &[],
    discover,
    // Conda's list says which environments there are: one no longer in it is gone, even
    // when its folder is still there.
    find: |look, old| listed(look).ok()?.iter().any(|l| l == &old.key).then(|| one(Path::new(&old.key)))?,
};

fn discover(look: &mut Look) -> Found {
    let lines = match listed(look) {
        Ok(l) => l,
        Err(e) => {
            // Not there: conda isn't used here. There and unreadable: said, and nothing found.
            let state = if e.kind() == std::io::ErrorKind::NotFound { "not on this machine" } else { "couldn't be read" };
            look.sources.push(Source::new("conda", "conda-env", "s_conda", &[], format!("conda's list: {state}")));
            return vec![];
        }
    };
    look.sources.push(Source::new("conda", "conda-env", "s_conda", &[], "conda's list: read".into()));
    lines.iter().filter_map(|l| one(Path::new(l))).map(|r| { let d = r.path.clone(); (r, d) }).collect()
}

/// Conda's own list of environments, one path a line.
fn listed(look: &Look) -> std::io::Result<Vec<String>> {
    let text = std::fs::read_to_string(&look.cfg.conda_list)?;
    Ok(text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// One environment as it is now, by its key; None when it is gone.
fn one(dir: &Path) -> Option<Resource> {
    // `conda-meta` says it is an environment; the identity is the environment's own folder.
    std::fs::metadata(dir.join("conda-meta")).ok()?;
    let m = crate::platform::meta(&std::fs::symlink_metadata(dir).ok()?);
    let key = dir.to_string_lossy().into_owned();
    Some(Resource {
        id: id_for(Path::new(&format!("conda-env:{key}"))),
        kind: "conda-env".into(),
        name: dir.file_name()?.to_string_lossy().into_owned(),
        // The folder itself (its device and inode, from the platform) and when it last
        // changed: a folder made again at the same path is another resource.
        fingerprint: format!("{}:{}|{:?}", m.dev, m.ino, m.modified),
        path: Some(dir.to_path_buf()),
        method: Method::None,          // a kind that only shows has no method
        key,
        ..Default::default()
    })
}
```

Register it: `mod conda;` in `lib.rs`, and a line in `provider::ALL` in `provider.rs`.
Order matters only for a provider that `needs` another. `conda_list` is a new field of
`Config`, so tests point it at a temp dir. Words as for a kind: `kind_conda-env`,
`kinds_conda-env`, `f_conda_env`, `f_cb_conda_env` and `s_conda` in the ten languages.

**Take out:** delete its file, its line in `provider::ALL` and its kinds.

**Keep working:** a source that changes finds nothing until the provider is fixed, and the
scan says the source couldn't be read. It never guesses.

**Test:** real files in a temp dir: a list and two environments are found; a missing list
finds nothing and says so; `find` gives None for an environment that is gone. Never a real
worktree. Add an environment and its list to the made-up machine in `tests/providers.rs`.

## A check

**Add:** free, since it only keeps more. It is written once, wherever many kinds need it.

The example: a git repository of its own inside a folder (another project's work). Build
folders and worktrees' build folders both need it.

```rust
pub const REPO_INSIDE: CheckDecl = CheckDecl {
    id: "repo_inside",
    applies: Applies::Chosen,                    // the kinds that list Check::RepoInside
    finds: &[("nested_repo", Type::Value)],      // every holding it can find
    look,
};

/// A `.git` anywhere under the resource's folder: another project's work.
fn look(r: &Resource, _: &Params, _: &Facts) -> Looked {
    // Its own rule: a resource with no place on the disk has no folder to hold a repo.
    let Some(dir) = &r.path else { return Looked::NotApplicable };
    match has_git_inside(dir) {
        Ok(true) => Looked::Found(&["nested_repo"]),
        Ok(false) => Looked::Found(&[]),
        // A folder that can't be read whole may hold one: never "none found".
        Err(_) => Looked::CouldntLook,
    }
}
```

- **Register it** in the list of checks, as a provider is in `provider::ALL`.
- **Its words:** `f_nested_repo` in the ten languages, and `ev_q_` with its id.
- **The kinds that need it** add `Check::RepoInside` to their `checks`. Their checks stay
  what they were, or grow.

A check only one kind needs may live with its provider; it is still a check, and the core
asks it as any other. When a second kind needs it, it moves out and is written once. A
check that applies to every resource is added the same way, and no kind can refuse it.

**Take out:** only with the owner's word. Removing or weakening a check lets more go,
for every kind that chose it.

**Keep working:** every failure says "couldn't look". A check that wasn't asked, was cut
off or is turned off is `unknown` too.

**Test:** once, beside it: it finds the holding (a folder with a `.git` inside), finds
none where there is none, and a failure (a folder that can't be read) is `unknown`.

## A holder

**Add:** one file for the program, in `crates/sparekit-core/src/holders/`, and a line in
`holders::ALL` (`holders/mod.rs`).

A program sparekit knows only by its processes is a few lines, in `holders/others.rs`:

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent", name: "My Agent",
    programs: &["myagent"], packages: &["@example/myagent"],
    ..Holder::NONE
};
```

What it holds is then found by checks that read the system. A program that keeps records
says where, and how to read them. The example: My Agent keeps one file for each
conversation in `~/.myagent/threads/`, with the folder it works in.

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent", name: "My Agent",
    programs: &["myagent"], packages: &["@example/myagent"],
    makes: Makes {
        worktrees: Some(".myagent/worktrees"),
        scratch: None,
        data: &[("My Agent", ".myagent/threads", "chats")],
    },
    records: &[Records { place: ".myagent/threads", read: read_threads }],
    child: None,
    ..Holder::NONE
};

/// One conversation for each file: `{ "cwd": "/abs/path", "archived": false }`.
/// States only: what an open conversation holds is said by the check, not here.
fn read_threads(dir: &Path, running: bool) -> Read<Vec<State>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        // Not there, and none runs: it doesn't run on this machine.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !running => return Read::Absent,
        // Not there while one runs: it may keep them elsewhere.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Unreadable { place: dir.into(), how: "elsewhere" },
        // There and can't be opened.
        Err(_) => return Read::Unreadable { place: dir.into(), how: "closed" },
    };
    let mut states = Vec::new();
    for e in rd {
        // An entry that can't be listed may be any session: the records are unread.
        let Ok(e) = e else { return Read::Unreadable { place: dir.into(), how: "closed" } };
        if !e.path().extension().is_some_and(|x| x == "json") {
            continue;
        }
        let v: Option<serde_json::Value> = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
        // One file that can't be read may name any folder: the records are unread.
        // It must name a whole path: an empty or relative one names no folder.
        let Some(cwd) = v.as_ref().and_then(|v| v["cwd"].as_str()).filter(|c| Path::new(c).is_absolute()) else {
            return Read::Unreadable { place: e.path(), how: "broken" };
        };
        // An empty or unknown value doesn't say it is archived.
        if v.as_ref().and_then(|v| v["archived"].as_bool()) == Some(true) {
            continue;
        }
        states.push(State::Conversation { works_in: canon(Path::new(cwd)) });
    }
    Read::Read(states)
}
```

A holder finds no holding, decides nothing and chooses no resources
([model.md](model.md#12-an-example-a-holder)). It needs no words: texts take its `name`.

**Take out:** delete its file and its line, with the owner's word: what only its records
held may now be offered. Run the same fixture before and after, and compare what is
offered; every resource offered after and not before is named in the change.

**Keep working:** a changed record format reads as `unknown` (`broken` or `version`) until
the holder follows it, never as an empty list.

**Test:** fixture records in a temp dir, for each of: read (an open conversation is
reported, an archived one isn't), broken, absent, and elsewhere (not there while the
program runs). Every holder with records passes
`a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable`: add it there.

## A platform

**Add:** one file in `platform/` that gives every fact and says, for each method, whether
it can carry it out there; the compiler lists what it hasn't answered
([providers.md](providers.md#the-platform)). Then the system opens in the fixed order of
[systems.md](systems.md#opening-a-system-step-by-step), each step on a real machine, and
each kind only shows there until the owner's word.

**Take out:** its kinds go back to only showing there.

**Keep working:** a fact that fails is `unknown`; a method it can't carry out is `review`.

**Test:** the shared cases of [model.md](model.md#13-cases-the-model-must-hold) on that
system, in a container and on a real machine, and its own tests.

## Documenting a module

Every module says what it is in one fixed form, **in its own code, beside its
declaration**. No module has a page of its own in `docs/`: a page apart from the code
falls behind it.

**Document what the declaration can't say; never keep one fact in two places.** A kind's
id, action, checks, and the words for what it loses and how it comes back are in its
declaration, and the page shows them; a provider's kinds are in its `kinds`. The comment
says the rest, under the same headings for every module of a sort. A heading with nothing
to say says "none". Every comment ends with **Tested by**: the file and the name of each
test, and the documentation test fails when a named test doesn't exist.

**Where the comment goes**, so the compiler keeps it:

| The module is | The comment |
|---|---|
| a file of its own (a provider, a platform) | `//!` at the top |
| a named item (a function, a const, a check, a holder: several share a file) | `///` above it |
| a line in a list (a kind in its provider's `kinds`) | `//` above the line: `///` there is a warning (`unused_doc_comments`) and reaches no docs |

**What a kind loses is said in three parts**, in its declared words, not in the comment:
what is lost, what comes back and how, and **what can't come back**. Xcode's DerivedData
loses build products, the index and the build logs; the next build makes products and an
index again, with a full re-index; the old build logs never come back.

**A kind**

```rust
// Found from: ~/Library/Developer/Xcode/DerivedData, one folder per project.
// The owner's word: may move to the Trash (date).
// Tested by: tests/caches.rs derived_data_used_recently_is_kept_and_an_old_one_is_removable
Kind { id: "xcode-derived", .. },
```

**A provider**

```rust
//! Source: what it reads to know the resources exist (git, simctl, a tool's folder).
//! Source absent: what it finds then (nothing), and what the scan says.
//! Source unreadable: what it finds then (nothing), and what the scan says.
//! Doesn't see: what it can't find, and why.
//! Tested by: tests/<file>.rs <test name>, one line each.
```

**A check**

```rust
/// Reads: what it looks at (the machine's open files, git's reflog, a folder's dates).
/// Applies to: every resource, or the kinds that choose it; when it doesn't apply, and why.
/// Finds: the holdings, each with its type (use, value, unknown, review).
/// Couldn't look: what counts as that, a partial answer included.
/// Tested by: a holding found, none found, and a failure that is unknown, each by name.
```

**A holder**

```rust
/// Program: its name, and how its processes are told (program names, packages).
/// Records: which ones (its sessions, its worktrees), their format, and the versions it
///   knows. Where they are on each system is the platform's, not written here.
/// Not read: what reads as unreadable (closed, broken, a version it doesn't know, elsewhere).
/// Processes under a session: what is Own, what is Asked; the rest is Unknown.
/// Tested by: fixture records, read, broken, absent and elsewhere, each by name.
```

What it reads its records into, and where the program makes worktrees and scratch
folders, are in its code (`states`, `makes`): not repeated here.

**A platform**

```rust
//! System: which one, and its step in the order a system opens in.
//! Facts it gives: and the ones it can't, which are unknown; where each program keeps
//!   its records on this system.
//! Methods it carries out: and the ones it can't, which are review.
//! Tested by: the shared cases on this system, and its own tests, by name.
```

**Until a module is written in this form, its section in [design.md](design.md) is its
specification.** When it is, what its declaration and comment now say leaves that page,
and a line naming the module stays: design.md keeps what belongs to no one module (the
principle, the safety rules, the checks on every resource, the core, the ways in).

**A test holds the form**, as one holds the words in ten languages: a module whose comment
lacks a heading, or names a test that doesn't exist, fails it.

## Run

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

and a real `sparekit scan` on your machine: never `remove`.

## What the core's tests hold for every module

Every kind's checks exist; every holding a module can find is declared and has words in
every language; a check not answered is `unknown`; nothing acts without its line in the
log.

Nothing is loaded while sparekit runs: every kind, provider, check and holder is compiled
in. Code from outside, in a program that deletes files, is a risk sparekit doesn't take.
The one way in with no code is a claim, and a claim only keeps.

## Checklist

| | Kind | Provider | Check | Holder |
|---|---|---|---|---|
| Add | a line in its provider's `kinds` | `src/<name>.rs`, `provider::ALL`, `mod` in `lib.rs` | once, where many kinds need it; listed in each kind's `checks`, or applying to every resource | `src/holders/<name>.rs` or a line in `others.rs`; `holders::ALL` |
| Words | `kind_`, `kinds_`, `f_`, `s_` in ten languages | the same, for each kind | `f_` for each holding, `ev_q_` in ten languages | none |
| Take out | the user's switch (`skip_kinds`); in code, delete the line and add its id to the retired ids | delete it and its kinds, their ids retired | the owner's word | the owner's word; the same fixture before and after, every newly offered resource named |
| Keep working | its words; the checks it chooses exist | a changed source finds nothing until fixed | every failure says "couldn't look" | a changed format reads as `unknown` |
| Test | its provider's, in a temp dir; `tests/providers.rs` | real files in a temp dir; `tests/providers.rs` | finds the holding; a failure is `unknown` | read, broken, absent, elsewhere |
| Document | `//` over its line: found from, owner's word, tested by; its words say lost, comes back, can't come back | `//!`: source, absent, unreadable, doesn't see, tested by | `///`: reads, applies to, finds, couldn't look, tested by | `//!`: program, records and format, not read, processes, tested by |
| Owner's word | to let it act | to let its kinds act | to take out or weaken | none to read records; a `child` that lets more be stopped needs it |
