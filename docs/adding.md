# Adding a kind, a provider, a check or a holder

*English · [עברית](he/adding.md)*

Step by step, with a whole example of each. What each part is, is in [model.md](model.md);
how they fit, in [architecture.md](architecture.md); every field, in
[providers.md](providers.md); the safety rules, in
[design.md](design.md#safety-rules--every-module-keeps-them).

## Which one you need

| You want sparekit to… | Add |
|---|---|
| find a new family of resources from a source a provider already asks (a folder under `~/.gradle`, another of Xcode's folders) | **a kind** in that provider |
| find resources that only a new source says exist (a tool's own list, a command no provider runs) | **a provider**, with its kinds |
| check something on resources of more than one kind | **a general check** |
| read the records of an agent, an app or a tool that says what it uses | **a holder** |
| keep a folder while your own tool works in it, with no code in sparekit | **a claim**: a file, see [providers.md](providers.md#a-claim) |

None of them decides or removes: the core does. Each of them can only make sparekit keep
more, except moving a kind from `show` to removing, which needs the owner's word.

## A kind in an existing provider

The example: the Gradle daemon's folders, `~/.gradle/daemon/<version>`, one for each Gradle
version that ran a daemon. They sit beside the Gradle distributions the caches provider
already finds, so this is a new kind there, not a new provider.

### 1. The declaration

In the provider's `kinds` (`caches.rs`):

```rust
Kind {
    id: "gradle-daemon",
    name: "Gradle daemon folder",

    // A new kind starts as show: listed, never offered.
    action: Action::Show,

    // General checks: chosen here, run by the core.
    general: &[
        Check::Recent { days: Rule::ToolDays, paths: &["."] },
        Check::ProcessInside,
    ],

    // Its own check: is this version still asked for by a project's Gradle wrapper?
    // The provider runs it, and answers it with facts it declares.
    own: &["needed"],

    loses: "gradle_daemon",          // the daemon's logs and registry for this version
    comes_back: "cb_gradle_daemon",  // the next build with this version makes it again
}
```

Not in it, because it always applies: the general holder (a file open in it, "always
keep", a claim) and every holder whose records name the folder.

### 2. The provider's code

- **`discover`**: one resource for each folder under `daemon/`, keyed by its path, named
  by its version, with a source for the folder it read.
- **The own check**: whether a project's wrapper asks for that version. Each fact that
  answers it goes in `answers` under `needed` (`version_used`, `version_unclear`), with its
  English in `words`. "Couldn't tell" is a fact too: it holds, as unknown.
- **`find`**: the same folder as it is now, for the look again; None when it is gone.

The folder comes from `Config`, so the provider's tests point it at a temp dir.

### 3. Words in ten languages

In each `crates/sparekit-core/src/lang/*.json` (ar, de, en, es, fr, he, ja, pt, ru, zh):
`kind_gradle-daemon` (one), `kinds_gradle-daemon` (the group), `f_` and the code of every
fact it adds (`f_gradle_daemon`, `f_cb_gradle_daemon`, those of its own check), and `s_`
for a new source. The tests in `contract.rs` name every one missing, in every language.

### 4. Tests

- In the provider, in a temp dir: what it finds, and what its own check holds.
- In `tests/providers.rs`, the made-up machine every provider runs on together: put a
  daemon folder there, and add `gradle-daemon` to the kinds that must be found.

## A provider for a new source

The example: conda's environments. Only conda's own list says where they are, and no
provider reads it, so this is a new provider. Each environment is a folder; its action
will be `trash`.

### 1. The file

`crates/sparekit-core/src/conda.rs`:

```rust
//! Conda's environments: each a folder conda made, listed in `~/.conda/environments.txt`.
//! It removes nothing and decides nothing.

use crate::model::{Fact, Method, Resource, Source};
use crate::provider::{Action, Check, Found, Kind, Look, Provider, Rule};
use crate::util::id_for;
use std::path::Path;

pub const KIND: &str = "conda-env";

pub const PROVIDER: Provider = Provider {
    id: "conda",
    kinds: &[Kind {
        id: KIND,
        name: "conda environment",
        action: Action::Show, // the owner moves it to Trash
        general: &[
            Check::Recent { days: Rule::ToolDays, paths: &["conda-meta"] },
            Check::ProcessInside,
        ],
        own: &["needed"],
        loses: "conda_env",
        comes_back: "cb_conda_env",
    }],
    // For each own check, every fact that may answer it.
    answers: &[("needed", &["conda_base"])],
    // Its facts in English. `{name}` is the fact's value of that name.
    words: &[
        ("conda_env", "the packages installed in this environment"),
        ("cb_conda_env", "`conda env create` from its environment file, if you kept one (a download)"),
        ("conda_base", "conda's base environment: conda itself runs from it"),
    ],
    needs: &[],
    on: |cfg| cfg.caches,
    discover,
    find: |_, old| one(Path::new(&old.key)),
};

fn discover(look: &mut Look) -> Found {
    let list = look.cfg.conda_list.clone();
    let text = match std::fs::read_to_string(&list) {
        Ok(t) => t,
        Err(e) => {
            // Not there: conda isn't used here. There and unreadable: said, and nothing found.
            let state = if e.kind() == std::io::ErrorKind::NotFound { "not on this machine" } else { "couldn't be read" };
            look.sources.push(Source::new("conda", KIND, "s_conda", &[], format!("conda's list: {state}")));
            return vec![];
        }
    };
    look.sources.push(Source::new("conda", KIND, "s_conda", &[], "conda's list: read".into()));
    text.lines()
        .filter_map(|l| one(Path::new(l.trim())))
        .map(|it| { let dir = it.path.clone(); (it, dir) })
        .collect()
}

/// One environment as it is now; None when it is gone.
fn one(dir: &Path) -> Option<Resource> {
    let m = std::fs::metadata(dir.join("conda-meta")).ok()?;
    let key = dir.to_string_lossy().into_owned();
    Some(Resource {
        id: id_for(Path::new(&format!("{KIND}:{key}"))),
        kind: KIND.into(),
        name: dir.file_name()?.to_string_lossy().into_owned(),
        key,
        fingerprint: format!("{:?}", m.modified().ok()),
        path: Some(dir.to_path_buf()),
        method: Method::Trash,
        // Its own check: a holding of type value when it is the base environment.
        holdings: needed(dir).into_iter().collect(),
        facts: vec![Fact::new("conda_env", &[]), Fact::new("cb_conda_env", &[])],
        ..Default::default()
    })
}

fn needed(dir: &Path) -> Option<Fact> {
    dir.join("condabin").is_dir().then(|| Fact::new("conda_base", &[]))
}
```

What each part says is in [providers.md](providers.md#a-provider). `conda_list` is a new
field of `Config`, so the tests point it at a temp dir.

### 2. Register it

- `lib.rs`: `mod conda;`
- `provider.rs`: a line in `ALL`. Order matters only for a provider that `needs` another.

### 3. Words and tests

As for a kind: `kind_conda-env`, `kinds_conda-env`, `f_conda_env`, `f_cb_conda_env`,
`f_conda_base` and `s_conda` in the ten languages; its own tests in a temp dir; an
environment and its list on the made-up machine in `tests/providers.rs`.

## A general check

When a check is needed by more than one kind, it is written once, in the core. The example:
a git repository of its own inside a folder (another project's work), which build folders
and worktrees' build folders both check today in their own code (`nested_repo`).

1. **The check**, in the core's `Check`, with its parameters: `Check::RepoInside`.
2. **Its implementation**, once, in the core: it looks for a `.git` under the resource's
   folder, and gives `nested_repo` when it finds one (a holding of type value) and a fact of
   its own when it can't read the folder (unknown).
3. **Its facts and their words**, the core's: English beside the check, `f_` and each code
   in the ten languages, and `ev_q_` and the check's id if it is new.
4. **Its tests**, once, in the core: found, not found, can't be read.
5. **The kinds that need it** list it in `general`, and their providers drop their own
   code for it and its facts from their `answers`. Each kind's checks then stay what they
   were, or grow; a test of each provider shows it.

Adding a general check only adds holdings. Changing or removing one changes every kind that
chose it, and needs the owner's word.

## A holder

### 1. The file

One file in `crates/sparekit-core/src/holders/`. A holder sparekit knows only by the
programs it runs as is a few lines, in `holders/others.rs`:

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent",
    name: "My Agent",
    programs: &["myagent"],
    packages: &["@example/myagent"],
    ..Holder::NONE
};
```

That tells its processes apart. It holds nothing by itself: what holds is what the general
holder and the kinds see.

A holder whose program keeps records says where, and how to read them. The example: My
Agent keeps one file for each conversation in `~/.myagent/threads/`, with the folder it
works in.

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent",
    name: "My Agent",
    programs: &["myagent"],
    packages: &["@example/myagent"],

    // Where it keeps what it makes. Not a holding.
    makes: Makes {
        worktrees: Some(".myagent/worktrees"),
        scratch: None,
        data: &[("My Agent", ".myagent/threads", "chats")],
    },

    // Its records, and how to read them.
    records: &[Records { place: ".myagent/threads", read: read_threads }],

    child: None,
    ..Holder::NONE
};

/// One conversation for each file: `{ "cwd": "/abs/path", "archived": false }`.
/// States only: that an open conversation holds its folder is the general holder's rule.
fn read_threads(dir: &Path) -> Read<Vec<State>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        // No folder: it doesn't run on this machine.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Absent,
        // There and can't be opened: unknown on everything it could name.
        Err(_) => return Read::Unreadable { place: dir.into(), how: "closed" },
    };
    let mut states = Vec::new();
    for e in rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")) {
        let v: Option<serde_json::Value> = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
        // One file that can't be read may name any folder: the records are unread.
        let Some(cwd) = v.as_ref().and_then(|v| v["cwd"].as_str()) else {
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

The reader is given its folder, under the home folder, so its tests point it at a temp
dir. What it doesn't do: decide, give a state its meaning, take a holding away, or choose
resources ([model.md](model.md#7-an-example-a-holder-under-the-model)).

### 2. Register it

A line in `holders::ALL` (`holders/mod.rs`). No text in any language names a holder: the
texts take its `name`.

### 3. Tests

Every holder with records passes
`a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable`: add it there.
Then its own tests, in a temp dir: an open conversation is reported, an archived one isn't.

A new holder whose holdings would let something be stopped or removed that wasn't before
needs the owner's word, as the general holder does.

## Run

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

and a real `sparekit scan` on your machine: never `remove`.

## From show to removing

A new kind is listed and never offered. Moving it is one line in its declaration,
`action: Action::Show` to `Action::Trash` (or `Vendor`, `Stop`), reviewed by the owner.
That review is where its checks are judged enough: recent use above all, and what its own
checks hold. Its tests show its resources held by each of them.

## Taking one out

- **One kind, by the user**: its id in `skip_kinds` in the settings, or its switch on the
  page ([providers.md](providers.md#turning-a-kind-off-skip_kinds)).
- **A whole part of the scan, by the user**: `skip` in the settings (`devices`, `caches`,
  `ai`, `processes`), or `scan --no-devices`, `--no-caches`, `--no-ai`, `--no-processes`
  for one run.
- **In code**: delete its line from `provider::ALL`, `holders::ALL` or its provider's
  `kinds`. The file stands by itself, and the tests say what still names it.

Nothing is loaded while sparekit runs: every kind, provider, check and holder is compiled
in. Code from outside, in a program that deletes files, is a risk sparekit doesn't take.
The one way in with no code is a claim.

## Checklist

| | Kind | Provider | General check | Holder |
|---|---|---|---|---|
| Where | a `Kind` in its provider's `kinds` | `src/<name>.rs` | the core's `Check` | `src/holders/<name>.rs`, or a line in `others.rs` |
| Registered | in `kinds` | `provider::ALL`, `mod` in `lib.rs` | listed in each kind's `general` | `holders::ALL` |
| Words | `kind_`, `kinds_`, `f_`, `s_` in ten languages | the same, for each kind | `f_`, `ev_q_` in ten languages | none |
| Tests | its provider's, and `tests/providers.rs` | its own, and `tests/providers.rs` | once, in the core | the records test, and its own |
| Removes anything? | never: the core does; it starts as `show` | never: the core does; its kinds start as `show` | never | never |
| Owner's word | to leave `show` | to leave `show` | to change or remove one | when it would let more go |
