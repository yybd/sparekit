# Providers, holders and claims: the formats

The formats in detail. How the parts fit, and the words, are in
[architecture.md](architecture.md); the safety rules are in
[design.md](design.md#safety-rules--every-module-keeps-them).

## A provider

A file with one `Provider` (`provider.rs`), and a line in `provider::ALL`, in the order
they run.

| Field | What it says |
|---|---|
| `id` | Its name |
| `kinds` | Every kind it may find: each a `Kind` (below) |
| `words` | Its facts in English, by code. `{name}` is the fact's value of that name |
| `answers` | For each question its kinds ask, every fact that may answer it |
| `needs` | Whose results it reads: `worktrees`, or another provider's id. It runs after them, and not at all when one of them is off |
| `on` | The part of the scan the user can turn off |
| `discover` | What it finds, each with the folder to measure, and the `Source`s it looked at |
| `find` | One resource as it is now, for the look again before it is removed. None when it is gone |

### A kind

| Field | What it says |
|---|---|
| `id` | In codes and in the report: `build-dir` |
| `name` | What one is called, in English. The page's words are `kind_` and the id |
| `action` | One of the core's: `show`, `trash`, `vendor`, `stop`, `worktree` |
| `asks` | The questions it asks of each, beyond the core's own |

A kind is made with `show`, `trash`, `vendor` or `stop`. A kind that is shown asks nothing
and hands out nothing removable, whatever its items say. **A new kind starts as show**;
moving it to removing is a change of its own, with the owner's word.

### The questions

| Action | The core asks | A kind may ask |
|---|---|---|
| show | nothing | nothing |
| trash, vendor | `use` (a file open in it), `keep`, `claims`, `worth` | `use`, `made_by`, `recent`, `needed`, `work`, `other` |
| stop | `keep` | `use`, `recent`, `made_by` |
| worktree | `processes`, `claims`, `keep` | `changes`, `sessions`, `desktop`, `chat`, `recent`, `git`, `files` |

Every question a kind asks has its facts declared in `answers`. A fact the provider
didn't declare stops a test build; in a release it is a question of its own (`other`),
which keeps the resource. Why a shown kind is only shown is answered under `action`.

### Words

Its facts and kinds in English are in its own file. The ten languages are in
`lang/*.json`: `f_` and the code for a fact, `kind_` and the id for a kind, `s_` for a
source. A test fails when any language lacks one.

### What it may not do

- Remove anything, or say anything is free. It names a method; the core carries it out,
  and only one its kind's action allows.
- Find a kind it didn't declare: that is shown, never removed.
- Ask less than the core's questions: they are asked of every resource whatever the
  provider says.

## A holder

A file in `holders/` with one `Holder`, and a line in `holders::ALL`. Every part but the
names is optional.

| Field | What it says |
|---|---|
| `id`, `name` | `codex`, `Codex` |
| `programs`, `packages`, `apps`, `is` | How to tell it among running processes |
| `worktrees` | Where it makes worktrees, under the home folder |
| `chats` | Its data folder, and how its list of conversations is read |
| `data` | What it keeps on disk, for the list of agents' data |
| `registry` | A registry of the worktrees its sessions hold |
| `running` | Its sessions running now |
| `scratch` | The folder its sessions make scratch folders in |
| `idle` | Its sessions that aren't archived, running or not |

**A holder's file says what it found, never what it means.** A list of conversations is
`Absent` (it keeps none here), `Unreadable` (one is there and wasn't read: every worktree
stays) or `Read` (how many, how many open, and the folder each open one works in). That an
open conversation holds its folder, and that an unread list keeps everything, are the
core's rules, the same for every holder. Texts in the ten languages take the holder's name
(`{agent}`), so another holder adds no text. A test every holder with a list passes: a list
that isn't there is absent, and a broken one is unreadable, never an empty list that was
read.

## A claim

A tool sparekit doesn't know (a private agent, a nightly script, a company's own tool)
says it is using a folder by writing a file into `claims/` in sparekit's state folder
(`~/Library/Application Support/sparekit/claims/`):

```json
{ "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"], "until": 1767000000 }
```

- Everything at, under or holding a claimed path stays, with `by` as the reason.
- **A claim can only keep.** Nothing in the file can say a folder is free, so nobody has
  to be trusted to write one. The worst a wrong claim does is keep something that could
  have gone.
- `until` (unix seconds) is optional. A claim without it holds until its file is removed.
  One whose time has passed is ignored.
- A claim that can't be read (not JSON, another version, no `by`, a path that isn't
  whole) may name anything: while it is there nothing with a place on disk is offered,
  and the scan names the file.
- A claim written after the scan stops the removal at the look again.
- Only `*.json` files are read: a note beside them is not a claim.

## An MCP client

A function in `interfaces/mcp.rs`, and a line in `CLIENTS`: whether the client is on this
machine, whether sparekit's MCP server is connected to it, and how to connect it.

## The platform

Every question asked of the system (processes, open files, free space, the machine's id,
a process's memory, a file's numbers, what a folder holds, the alert) is in `platform/`.
No other file names a system, calls one or runs one of its programs, and a test fails
when one does (`the_system_is_asked_from_one_place`). The folder answers; it decides
nothing.

| File | Holds |
|---|---|
| `mod.rs` | the table of questions, the types every system answers with, the test |
| `unix.rs` | what macOS and Linux answer the same way |
| `macos.rs`, `macos_files.rs` | the rest, as macOS answers it |
| `linux.rs` | the rest, as Linux answers it |
| `procfs.rs` | reading a folder shaped like `/proc`; it is given the folder, so its tests run on every system |

**The format: one question, one answer for each system.** Every system gives the same
functions and constants, by the same names; the core calls `platform::processes()` and
doesn't know which system it is on. The table of them is at the top of `platform/mod.rs`.
Three things run through it:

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

Every resource the core may remove or stop carries one: every question of its kind, where
its answer came from, whether that was read (`read`, `absent`, `off` by settings, `skipped`
because something else already keeps it, or `unread`), and what it found.

- **It may go only when every question was read and found nothing.** The verdict and the
  set have to agree; a test build stops when they don't.
- Of a worktree, every session that holds it is in the set, not only the one that worked
  last, and `chat` is asked once for each holder whose list is read.
- The page shows the whole set under "What was checked", and `sparekit explain` lists it.
