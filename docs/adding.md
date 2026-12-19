# Adding a resource provider or a resource holder

Step by step, with a whole example of each. What the parts are and how they fit is in
[architecture.md](architecture.md); every field is in [providers.md](providers.md); the
safety rules are in [design.md](design.md#safety-rules--every-module-keeps-them).

## Which one you need

| You want sparekit to… | Add a |
|---|---|
| find something new that takes disk or memory: a cache, a model folder, a kind of VM | **resource provider** |
| know that a program uses resources: a new coding agent, an IDE, a tool of yours | **resource holder** |
| keep a folder while your own tool works in it, with no code in sparekit | **claim**: a file, see [providers.md](providers.md#a-claim) |

A **resource provider** finds resources and says what to check about each. A **resource
holder** says who uses them. Neither decides: the core decides whether a resource may go,
and only the core removes it.

## A resource provider

### 1. The file

One file in `crates/sparekit-core/src/`, here `pip_cache.rs`, with the provider and what it
finds. This one finds pip's download cache:

```rust
//! pip's download cache: wheels and source archives pip fetched. pip downloads again what
//! it needs, so nothing is lost; it takes the next install longer.

use crate::model::{Fact, Method, Resource, Source};
use crate::provider::{trash, Found, Look, Provider};
use crate::util::id_for;

pub const KIND: &str = "pip-cache";

/// For each question its kind asks, every fact that may answer it.
pub const ANSWERS: &[(&str, &[&str])] = &[("recent", &["recent", "age_unknown"])];

/// Its facts in English. `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[("pip_downloads", "packages pip downloaded; it fetches them again when needed")];

pub const PROVIDER: Provider = Provider {
    id: "pip-cache",
    // Starts as show: moving it to trash is a change of its own, with the owner's word.
    kinds: &[crate::provider::show(KIND, "pip cache")],
    words: WORDS,
    answers: ANSWERS,
    needs: &[],
    on: |cfg| cfg.caches,
    discover,
    find: |_, old| one(old.path.as_deref()?),
};

fn discover(look: &mut Look) -> Found {
    // A real provider takes its folder from `Config`, so its tests point it at a temp dir.
    let dir = crate::config::home().join("Library/Caches/pip");
    let state = if dir.is_dir() { "read" } else { "not on this machine" };
    look.sources.push(Source::new("pip-cache", KIND, "s_pipCache", &[], format!("pip's cache: {state}")));
    one(&dir).map(|it| (it, Some(dir))).into_iter().collect()
}

/// The resource as it is now; None when it is gone.
fn one(dir: &std::path::Path) -> Option<Resource> {
    let m = std::fs::metadata(dir).ok()?;
    let key = dir.to_string_lossy().into_owned();
    Some(Resource {
        id: id_for(std::path::Path::new(&format!("{KIND}:{key}"))),
        kind: KIND.into(),
        name: "pip cache".into(),
        key,
        fingerprint: format!("{:?}", m.modified().ok()),
        path: Some(dir.to_path_buf()),
        method: Method::Trash,
        facts: vec![Fact::new("pip_downloads", &[])],
        ..Default::default()
    })
}
```

What each part says:

- **`kinds`**: every kind it may find, each with its **action**. `show` is shown and never
  removed; `trash`, `vendor` and `stop` can be offered for removal or stopping. A kind
  that can be removed lists the **questions** it asks (`recent`, `use`, `made_by`,
  `needed`, `work`), beyond the four the core asks of everything.
- **`answers`**: for each question, every fact that may answer it. A fact not listed here
  stops a test build.
- **`words`**: each fact in English. The page's ten languages are in `lang/*.json`.
- **`discover`**: what it finds, each with the folder to measure, and a **source** for
  every place it looked. **`find`**: one resource as it is now, for the look again just
  before removal.
- **`key`** names the resource for good (here its path), **`id`** is a hash of its kind
  and key, and **`fingerprint`** is what must be unchanged when it is looked at again.

### 2. Register it

- `lib.rs`: `mod pip_cache;`
- `provider.rs`: a line in `ALL`. Order matters only for one that `needs` another.

### 3. The words in ten languages

In each `crates/sparekit-core/src/lang/*.json`: `kind_pip-cache` (one), `kinds_pip-cache`
(the group), `f_pip_downloads` for the fact, and `s_pipCache` for the source. The test
`contract.rs` names every one missing, in every language.

### 4. Something for it to find in a test

- Its own tests, in a temp dir: what it finds, and what keeps it.
- A line in `tests/providers.rs`, the made-up machine every provider runs on together:
  put something there for it to find, and add its kind to the list that must be found.
  That test checks what every resource must carry, whoever found it.

### 5. Run

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

and a real `sparekit scan`, never `remove`, on your machine.

### 6. To remove, not only show

Change `show(KIND, …)` to `trash(KIND, …, &["recent", …])`: one line, reviewed by the
owner. That review is where whether it asks enough is decided; recent use above all.

## A resource holder

### 1. The file

One file in `crates/sparekit-core/src/holders/`. A holder sparekit knows only by the program
it runs as is one line. In `holders/others.rs`:

```rust
pub const MYAGENT: Holder = Holder {
    id: "myagent",
    name: "My Agent",
    programs: &["myagent"],
    packages: &["@example/myagent"],
    ..Holder::NONE
};
```

That is enough for sparekit to say "My Agent is working here" when the program runs in a
folder, and to keep the folder while it does.

A holder that keeps a list of its conversations says where, and how to read it, in a file
of its own (`holders/codex.rs` is a whole example):

| Part | What it tells sparekit |
|---|---|
| `programs`, `packages`, `apps`, `is` | How to tell it among running programs |
| `worktrees` | Where it makes worktrees, under the home folder |
| `chats` | Its list of conversations, and the folder each open one works in |
| `data` | What it keeps on disk, for the list of agents' data |
| `registry` | Which worktrees its sessions hold |
| `running` | Its sessions running now |
| `scratch` | The folder its sessions make scratch folders in |
| `idle` | Its sessions not archived, running or not |

Every part but `id` and `name` is optional.

**A holder says what it found, never what it means.** A list of conversations is
`Absent` (none here), `Unreadable` (there and not read) or `Read`. The rules are the
core's, the same for every holder: an open conversation keeps the folder it works in, and
a list that couldn't be read keeps everything.

### 2. Register it

A line in `holders::ALL` (`holders/mod.rs`). No text in any language names a holder: the
texts take its `name`.

### 3. Test

A holder with a list passes `a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable`:
add it there. Then `cargo test --workspace`, and a real `sparekit scan`.

## Taking one out

- **Without code**: `skip` in the settings leaves parts of the scan out (`devices`,
  `caches`, `ai`, `processes`), and so do the `--no-…` flags of `scan`.
- **In code**: delete its line from `provider::ALL` or `holders::ALL`. The file stands by
  itself, and the tests say what still names it.

Nothing is loaded while sparekit runs: a provider or a holder is compiled in. Code from
outside, in a program that deletes files, is a risk sparekit doesn't take. The one way in
with no code is a claim.

## Checklist

| | Resource provider | Resource holder |
|---|---|---|
| A file | `src/<name>.rs` | `src/holders/<name>.rs`, or a line in `others.rs` |
| Registered | `provider::ALL`, `mod` in `lib.rs` | `holders::ALL` |
| Words | `kind_`, `kinds_`, `f_`, `s_` in ten languages | none |
| Tests | its own, and a line in `tests/providers.rs` | the list test, when it has a list |
| Removes anything? | starts as show; the owner moves it | never |
