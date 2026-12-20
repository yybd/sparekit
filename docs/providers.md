# The formats: kinds, providers, checks and holders

*English · [עברית](he/providers.md)*

Every format, field by field. What each one is, and why, is in [model.md](model.md); how
the parts fit is in [architecture.md](architecture.md); the safety rules are in
[design.md](design.md#safety-rules--every-module-keeps-them). Where the code doesn't match
these formats yet is in [gaps.md](gaps.md).

## A kind

A line in its provider's `kinds`. [model.md](model.md#10-an-example-a-kind) has a whole
one.

| Field | What it says |
|---|---|
| `id` | Its key in `skip_kinds`, the report, the page and the words: `build-dir` |
| `name` | What one is called, in English. The page's words are `kind_` and the id |
| `action` | One of the core's closed list (below) |
| `checks` | The checks it chooses, each with its parameters: `Check::Recent { days, paths }` |
| `loses` | The word for what is lost when one goes |
| `comes_back` | The word for how it comes back, and what that costs |

Not in it: the six checks that apply to every resource
([model.md](model.md#4-check)).

### Actions and methods

The core's closed lists. A kind chooses an action; the action allows only its own methods.
Adding to either needs the owner's word.

| Action | Methods |
|---|---|
| `show` | none: shown, never offered |
| `trash` | `trash` |
| `vendor` | `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall` |
| `worktree` | `worktree` |
| `stop` | `terminate`, `simctl-shutdown` |

**A new kind only shows.** Letting it act is a change of its own, with the owner's word.

## A provider

A file with one `Provider` (`provider.rs`), and a line in `provider::ALL`, in the order
they run. One provider for each source. How it finds is its own code.

| Field | What it says |
|---|---|
| `id` | Its name |
| `kinds` | Every kind it may find (above) |
| `words` | Its words in English, by code: its kinds' `loses` and `comes_back`, and the holdings of any check that lives with it. `{name}` is a value of that name |
| `discover` | What it finds, each with its key, fingerprint and the folder to measure, and a `Source` for every place it looked |
| `find` | One resource as it is now, by its key, for the look again before acting. None when it is gone |
| `needs` | Whose results it reads: `worktrees`, or another provider's id. It runs after them |

**What a provider may not do:** find a holding, decide, or act. It names a method; the core
carries it out, and only one its kind's action allows. A kind it didn't declare is shown,
never acted on. **A provider that fails finds nothing**, and nothing of its kinds is
offered.

## A check

Code that looks at one thing and finds, for each resource it applies to, the holdings there
are, or says it couldn't look ([model.md](model.md#4-check)). One declaration, written
once; [model.md](model.md#11-an-example-a-check) has a whole one.

| Field | What it says |
|---|---|
| `id` | Its name: `recent`. A kind chooses it with its own parameters: `Check::Recent { days, paths }` |
| `applies` | `Every`: to every resource, and no kind can refuse it. `Chosen`: to the kinds that list it in `checks` |
| `finds` | Every holding it can find, each with a code and its type (use, value, unknown, review). Each has words in every language |
| `look` | Its one implementation. It reads the resource, the kind's parameters and facts (what the platform gives, the states holders read), and gives one answer |

**The answers of `look`**, and no other:

| Answer | When | For the core |
|---|---|---|
| `NotApplicable` | by the check's own rule only (a file open in it, for a process) | the check is not counted |
| `CouldntLook` | it failed, was cut off, or saw only part of what could change the decision | an `unknown` holding |
| `Found(holdings)` | it looked | those holdings; none when the list is empty |

**Every check starts as not looked at**, and only its answer changes that: one that wasn't
asked or is turned off is an `unknown` holding too. A check written for one kind may live
with its provider; the core asks it as any other. When a second kind needs it, it moves
out and is written once.

**What a resource carries.** Every check asked of it, and for each its answer. It may go
only when every check that applies looked and found none. The answer and the checks have
to agree; a test build stops when they don't. Of a worktree, every session that holds it
is there, not only the one that worked last. The page shows them all under "What was
checked", and `sparekit explain` lists them.

## A holder

A file in `holders/` with one `Holder`, and a line in `holders::ALL`. One holder for each
program that uses resources. [model.md](model.md#12-an-example-a-holder) has a whole one.
Every field but the names is optional.

| Field | What it says |
|---|---|
| `id`, `name` | `claude`, `Claude Code` |
| `programs`, `packages`, `apps`, `is` | How to tell its processes: program names, npm packages it runs from, its app's names, or a test of the whole path |
| `makes` | Where it makes things: `worktrees` (under the home folder), `scratch` (the folder its sessions make scratch folders in), `data` (title, folder, kind, for the list of agents' data). Providers use it to find those resources and say whose they are |
| `records` | Each place it keeps records, and the function that reads it |
| `child` | For a process under one of its sessions: its own, one it was asked to run, or unknown |

**A holder finds no holding.** It reads records into states; the check that applies to
every resource reads every holder's states and says what each holds, once for every
program. A program with no records still has a holder when sparekit must tell its
processes (Gemini CLI, Aider).

### Reading records

Each reader gives a `Read`:

- **`Read::Absent`**: nothing there, and the program doesn't run. Nothing is held on its
  account.
- **`Read::Unreadable { place, how }`**: records there and not read. `how` is `closed`
  (couldn't open them), `broken` (couldn't make sense of them), `version` (a format
  sparekit doesn't read) or `elsewhere` (not found while the program runs: it may keep
  them elsewhere, as Claude Code under `CLAUDE_CONFIG_DIR`). An `unknown` holding on
  everything they could name, never an empty list.
- **`Read::Read`**: the states found.

**Each state names what it is about**: a path, or a pid with its start time. What it holds
applies to every resource it names, in every provider. The states today:

- **a session**: its pid and start time; idle since when, working, or unknown; the folder
  it works in; whether it can be gone back to; where it would be reopened;
- **a conversation open in a folder**;
- **a worktree held by a session**, and **a session open in the app**.

Texts in the ten languages take the holder's name (`{agent}`), so a new holder adds no text.

## A claim

Records in sparekit's own format, for a program sparekit has no holder for (a private
agent, a nightly script, a company's own tool). It writes a file into `claims/` in
sparekit's state folder (`~/Library/Application Support/sparekit/claims/`):

```json
{ "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"] }
```

- Everything at, under or holding a claimed path is held, with `by` as the one holding it.
- **A claim only keeps.** Nothing in the file can say a folder is free, so nobody has to be
  trusted to write one. The worst a wrong claim does is keep something that could have
  gone.
- `until` (unix seconds) is optional. Without it a claim holds until its file is removed.
  One whose time has passed is ignored.
- A claim that can't be read (not JSON, another version, no `by`, a path that isn't whole)
  may name anything: while it is there nothing with a place on the disk is offered, and the
  scan names the file.
- A claim written after the scan stops the action at the look again.
- Only `*.json` files are read: a note beside them is not a claim.

## Turning a kind off: `skip_kinds`

In the settings, the kinds that are off, by their ids:

```json
{ "skip_kinds": ["ios-backup"] }
```

**Not built yet:** the settings don't read `skip_kinds` today, and refuse it as a key they
don't know ([gaps.md](gaps.md)).

- **An id no kind has is an error in the settings**, which stops every removal until it is
  fixed: a mistyped id would otherwise leave on a kind the user meant to turn off. **A
  retired id** (of a kind taken out of the code, kept in the core's list) is not an error:
  the kind is gone, and the setting stays valid.
- **A resource of a kind that is off is still found and checked**, so it keeps protecting
  what contains it; it is not listed, not offered and not acted on. The report names the
  kinds that are off.
- **Turning one off keeps more, and is saved at once. Turning one on offers more**, and is
  saved only after a yes in a dialog of the system. Either change is written to the log
  first.
- **A removal or a stop refuses a resource of a kind turned off since the scan.**
- On the page, each kind has its switch.

**`skip`** turns off whole parts of the scan: `devices`, `caches`, `ai`, `processes`. An
entry not in that list is an error in the settings. The CLI's `scan` does the same for one
run with `--no-devices`, `--no-caches`, `--no-ai` and `--no-processes`.

## An MCP client

A function in `interfaces/mcp.rs`, and a line in `CLIENTS`: whether the client is on this
machine, whether sparekit's MCP server is connected to it, and how to connect it.

## The platform

Every question asked of the system (processes, open files, free space, the machine's id,
a process's memory, a file's numbers, what a folder holds, the alert) is in `platform/`.
No other file names a system, calls one or runs one of its programs, and a test fails when
one does (`the_system_is_asked_from_one_place`).

| File | Holds |
|---|---|
| `mod.rs` | the table of questions, the types every system answers with, the test |
| `unix.rs` | what macOS and Linux answer the same way |
| `macos.rs`, `macos_files.rs` | the rest, as macOS answers it |
| `linux.rs` | the rest, as Linux answers it |
| `procfs.rs` | reading a folder shaped like `/proc`; it is given the folder, so its tests run on every system |

**One question, one answer for each system.** Every system gives the same functions and
constants by the same names; the core calls `platform::processes()` and doesn't know which
system it is on. The table is at the top of `platform/mod.rs`.

- **Places by token.** The core writes `{caches}/pip`, and `place` says where that is:
  `~/Library/Caches/pip` on macOS, `~/.cache/pip` on Linux. The tokens are `{app}`,
  `{caches}` and `{data}`. Places only one system has (Xcode, the trash) come from
  `places`.
- **"None" is an answer.** `list_in_full` gives none on Linux, and the core reads file by
  file. `trash` is none on a machine with no trash, and sparekit's own trash takes its
  place.
- **Opening by steps.** `can_change` closes a whole system, and `ONLY_KINDS` opens one
  kind at a time. On a system where a kind's action can't be done, the check that applies
  to every resource finds a `review` holding.

A tool that belongs to someone else (`git`, `xcrun simctl`, `rustup`) is not the system:
it is run by the code that knows it. What is the same on every system (`sqlite.rs`,
`held.rs`) is outside the folder. A new system is one file here, three lines in `mod.rs`,
and an answer to each question; the compiler lists what it hasn't answered. The plan for
each is in [systems.md](systems.md).
