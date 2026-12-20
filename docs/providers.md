# The formats: kinds, providers, holders and claims

*English · [עברית](he/providers.md)*

Every format, field by field. What each one is, and why, is in [model.md](model.md); how
the parts fit is in [architecture.md](architecture.md); the safety rules are in
[design.md](design.md#safety-rules--every-module-keeps-them).

## A kind

A declaration in its provider's `kinds`. [model.md](model.md#6-an-example-a-kind-under-the-model)
has a whole one.

| Field | What it says |
|---|---|
| `id` | Its key in the report, on the page, in codes and in `skip_kinds`: `build-dir` |
| `name` | What one is called, in English. The page's words are `kind_` and the id |
| `action` | One of the core's closed list (below) |
| `general` | The general checks it chooses, each with its parameters. The core runs them |
| `own` | The checks only it needs. Its provider runs them, in its own code |
| `loses` | The word for what is lost when one goes |
| `comes_back` | The word for how it comes back, and what that costs |

Not in the declaration, because it always applies: the general holder, and every holder
whose records name the resource.

### Actions and methods

The core's two closed lists. A kind chooses an action; the action allows only its own
methods. Adding to either needs the owner's word.

| Action | Methods | The general holder's holdings checked |
|---|---|---|
| `show` | none | none: shown, never offered |
| `trash` | `trash` | a file open in it, "always keep", a claim |
| `vendor` | `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall` | a file open in it, "always keep", a claim |
| `worktree` | `worktree` | a file open in it, "always keep", a claim |
| `stop` | `terminate`, `simctl-shutdown` | "always keep": a process has no place on the disk to be open or claimed |

**A new kind starts as `show`.** Moving it to removing is a change of its own, with the
owner's word. A shown resource says why it is only shown, in a fact that answers `action`.

### Checks and their facts

A check has an id. The ids today: `action`, `use`, `recent`, `made_by`, `needed`, `work`
for resources on the disk and processes, and `changes`, `git`, `files` for a worktree. A
holder's states are checked as `sessions`, `desktop` and `chat`; `chat` once for each
holder whose conversations are read.

Each check is answered by facts. A general check's facts and their words are the core's. A
kind's own checks are answered by the facts its provider declares in `answers`. A fact
nobody declared stops a test build; in a release it is a check of its own (`other`), which
keeps the resource.

## A provider

A file with one `Provider` (`provider.rs`), and a line in `provider::ALL`, in the order
they run. How it finds is its own code.

| Field | What it says |
|---|---|
| `id` | Its name |
| `kinds` | Every kind it may find (above) |
| `discover` | What it finds, each with the folder to measure, and a `Source` for every place it looked |
| `find` | One resource as it is now, for the look again before removal. None when it is gone |
| `answers` | For each of its kinds' own checks, every fact that may answer it |
| `words` | Its facts in English, by code. `{name}` is the fact's value of that name |
| `needs` | Whose results it reads: `worktrees`, or another provider's id. It runs after them, and not at all when one of them is off |
| `on` | The part of the scan it belongs to, which `skip` turns off |

**What a provider may not do:**

- Remove anything, or say anything is free. It names a method; the core carries it out,
  and only one its kind's action allows.
- Find a kind it didn't declare: that is shown, never removed.
- Run a general check, or apply the general holder or a holder. The core does, whatever
  the provider says.

## A general check

A check the core runs, once, for every kind that chose it
([model.md](model.md#general-checks)). It has:

- **an id and its parameters**, which the kind sets: `Check::Recent { days, paths }` (was
  any of these paths touched within `days`; `days` a rule from the settings such as
  `tool_days`), `Check::ProcessInside` (a process runs from inside it);
- **one implementation** in the core, and its tests there;
- **its facts and their words**, the core's, in every language.

A check that more than one kind needs becomes a general check; one only a single kind needs
stays in its provider. Adding one only adds holdings. Changing or removing one changes
what every kind that chose it checks, and needs the owner's word.

## The general holder

One file: the holdings of every resource, of type use
([model.md](model.md#32-the-general-holder)), and the meaning of each state holders share:

| State a holder reports | What it means |
|---|---|
| A conversation open in a folder | it holds that folder |
| A session working | it holds itself and what it was asked to run |
| A worktree held by a session | the session holds that worktree |
| Records that can't be read | unknown, on everything they could name |

How much removing frees is not in it: the core measures that as part of removal. A change
to the general holder needs the owner's word, and a test fails when it changes.

## A holder

A file in `holders/` with one `Holder`, and a line in `holders::ALL`. One holder for each
place records are kept. [model.md](model.md#7-an-example-a-holder-under-the-model) has a
whole one. Every field but the names is optional.

| Field | What it says |
|---|---|
| `id`, `name` | `claude`, `Claude Code` |
| `programs`, `packages`, `apps`, `is` | How to tell its processes: program names, npm packages it runs from, its app's names, or a test of the whole path. Telling apart, not holding |
| `makes` | Where it keeps what it makes: `worktrees` (under the home folder), `scratch` (the folder its sessions make scratch folders in), `data` (title, folder, kind, for the list of agents' data). Not a holding: it lets providers find those resources and say whose they are |
| `records` | Each place it keeps records, and the function that reads it |
| `child` | How to tell a process of its own from one it was asked to run |

### Reading records

Each reader gives a `Read`:

- **`Read::Absent`**: nothing there. It doesn't keep records on this machine, and nothing
  is held on its account. Only "not found" means absent.
- **`Read::Unreadable { place, how }`**: records are there and weren't read. `how` is
  `closed` (couldn't open them), `broken` (couldn't make sense of them) or `version` (a
  format sparekit doesn't read). Unknown on everything they could name, never an empty
  list.
- **Read**: the states found.

**A holder reports states, never what they mean.** Each state names what it is about: a
path, or a pid with its start time. The states today:

- **a session**: its pid and start time; idle since when, working, or unknown; the folder
  it works in; whether its conversation can be gone back to; where it would be reopened;
- **a conversation open in a folder**;
- **a worktree held by a session**, and **a session open in the app**.

`child` answers, for a process under a session: its own, asked for, or unknown. Anything it
can't place is judged by the general holder's rule.

Texts in the ten languages take the holder's name (`{agent}`), so a new holder adds no text.

## A claim

A tool sparekit doesn't know (a private agent, a nightly script, a company's own tool)
says it uses a folder by writing a file into `claims/` in sparekit's state folder
(`~/Library/Application Support/sparekit/claims/`):

```json
{ "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"], "until": 1767000000 }
```

- Everything at, under or holding a claimed path is held, with `by` as the one holding it.
- **A claim can only keep.** Nothing in the file can say a folder is free, so nobody has
  to be trusted to write one. The worst a wrong claim does is keep something that could
  have gone.
- `until` (unix seconds) is optional. Without it a claim holds until its file is removed.
  One whose time has passed is ignored.
- A claim that can't be read (not JSON, another version, no `by`, a path that isn't
  whole) may name anything: while it is there nothing with a place on the disk is offered,
  and the scan names the file.
- A claim written after the scan stops the removal at the look again.
- Only `*.json` files are read: a note beside them is not a claim.

## Turning a kind off: `skip_kinds`

In the settings, the kinds that are off, by their ids:

```json
{ "skip_kinds": ["ios-backup"] }
```

- **An id no kind has is an error in the settings**, which stops every removal until it is
  fixed, as any error in them does.
- **A kind that is off is not listed, not offered and not acted on.** Its provider may
  still find it; the core drops it before the report. The report names the kinds that are
  off.
- **Turning one off keeps more, and is saved at once. Turning one on offers more**, and is
  saved only after the person says yes in a dialog of the system. Either change is written
  to the log before the settings.
- **A removal or a stop refuses a resource of a kind turned off since the scan.**
- On the page, each kind's row under "how each kind is judged" has its switch.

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
  file. `trash` is none on a machine with no trash, and the holding folder takes its place.
- **Opening by steps.** `can_change` closes a whole system, and `ONLY_KINDS` opens one
  kind at a time: a kind that isn't open is shown with the reason `not_here`.

A tool that belongs to someone else (`git`, `xcrun simctl`, `rustup`) is not the system:
it is run by the code that knows it. What is the same on every system (`sqlite.rs`,
`held.rs`) is outside the folder. A new system is one file here, three lines in `mod.rs`,
and an answer to each question; the compiler lists what it hasn't answered. The plan for
each is in [systems.md](systems.md).

## The evidence set

Every resource the core may remove or stop carries one: every check of it, who ran it (the
core, its provider, or a holder, named), whether it was read, and what it found.

| State | Means |
|---|---|
| `read` | looked at |
| `absent` | nothing of it on this machine |
| `off` | not looked at here, by the settings |
| `skipped` | not needed: something else already keeps it |
| `unread` | couldn't be read: a holding of type unknown |

- **It may go only when every check is `read`, `absent` or `off`, and found nothing.**
  The answer and the set have to agree; a test build stops when they don't.
- Of a worktree, every session that holds it is in the set, not only the one that worked
  last.
- The page shows the whole set under "What was checked", and `sparekit explain` lists it.
