# Other systems: the plan

*English · [עברית](he/systems.md)*

All of sparekit runs on macOS. Linux scans, removes and stops every kind, and brings back
what its method lets come back, from the command line, through an agent and in the app.
Windows answers every question and only scans (stage 9.1). This page is
what is the same on every system, what differs, and the order a system is opened in.
[linux.md](linux.md) and [windows.md](windows.md) hold each system's detail.

On those pages, *seen* was looked at on a real machine or in a container, and *check* is an
assumption to verify on a real machine first.

## What is the same, and what differs

The model ([model.md](model.md)) is the same on every system: resources and their keys,
kinds, providers, checks, holdings, holders, and the core, which asks every check, decides
and is the only part that acts. So are the core's closed lists (the actions, the methods
and the kinds a policy may name), the git logic, the page, the MCP protocol, the scan file
and the log.

What differs is in three places, and only these:

1. **The platform** (`platform/`): how the core looks and acts on this system
   ([model.md](model.md#7-core)). It answers every question asked of the system and carries
   out each method there. It decides nothing.
2. **Places**: where providers find resources and where holders read records. Each is
   written once, with a token (`{app}`, `{caches}`, `{data}`) or in `places`, and the
   platform says where it is on this system.
3. **Words**: texts that name the Trash, the Finder or Xcode.

From these follow the two things a system changes for a kind: **whether it has resources
there** (no Xcode, no simulators), and **whether the platform can carry out its action
there**. Moving to the Trash is carried out by sparekit's own trash where there is no trash;
a stop has no way to be carried out on Windows.

## The platform boundary

No file outside `platform/` names a system, calls one or runs one of its programs, and a
test fails when one does. Its files, its tokens for places and what "none" means as an
answer are in [providers.md](providers.md#the-platform).

A new system is one file in `platform/`, a few lines in `mod.rs`, and an answer to each
question. The compiler lists what it hasn't answered. For Windows, from a Mac or Linux,
`cargo-xwin` brings the C compiler the bundled SQLite needs:

```bash
cargo xwin check -p sparekit-core --target aarch64-pc-windows-msvc
```

## What each check needs from a system

Only checks find holdings ([model.md](model.md#4-check)). A check is the same on every
system; what changes is the platform answer it rests on.

| Check | Applies to | Rests on |
|---|---|---|
| A file open in it | every resource | `open_files` |
| A kind the user turned off | every resource | the settings; `inside` for what an action reaches |
| A process runs from it, or works in it | the kinds that choose it | `open_files`, `processes` |
| Used in the last N days | the kinds that choose it | `meta`: a file's times |
| "Always keep" | every resource | `one_form`, `inside`: a path's one form |
| What programs' records say they hold: a session that runs, a conversation open in a folder, records in sparekit's own format (a claim) | every resource | places, `processes`, `one_form`, `inside`; each holder reads its program's records into states ([model.md](model.md#6-holder)) |
| A terminal, a parent that still runs, an open connection, a service of the system | the kinds of processes that choose it | `processes`, `sockets`, `services` |
| Whether the action can be done here | every resource | `can` (per method), `can_change`, `ONLY_KINDS`, `trash`, the disk a path is on, `ask_to_end`; bringing back: `can_back` |
| Whether it frees enough | every resource | `meta`, `private_bytes` |

**What a check couldn't look at is an unknown holding, on every system.** When
`open_files` can't answer, every resource with a place on the disk has an unknown holding,
and nothing is removed. A holder's records that are there and can't be read are an unknown
holding on everything they could name. A system that answers a question wrongly is worse
than one that doesn't answer: the check takes the answer as looked at, and finds nothing.
So `open_files` is the answer each system must get right first, and `inside` the second:
a missed match means a folder in use looks free.

## Kinds on each system

| Kind | macOS | Linux | Windows |
|---|---|---|---|
| `worktree`, `worktree-build`, `build-dir`, `agent-temp` | yes | yes | planned |
| `cache` (shown only), `rust-toolchain`, `node-version`, `python-version` (shown only), `claude-version`, `gradle-dist`, `playwright-browser` | yes | yes | planned |
| `android-avd`, `android-image`, `android-sdk-part`, `android-ndk` | yes | yes, in Linux's places | planned |
| `ai-model`, `ai-data` (shown only) | yes | yes | planned |
| `vm` (shown only) | Colima, Lima, Podman, Docker Desktop, OrbStack, Parallels, UTM | Colima, Lima, Podman, libvirt | WSL 2 disks |
| `proc-dev`, `proc-mcp`, `proc-shell`, `proc-session`, `proc-emulator` | yes | yes | not offered: no way to ask a process to end ([windows.md](windows.md#stopping-a-process)) |
| `xcode-derived`, `xcode-device-support`, `xcode-archive`, `sim-device`, `sim-runtime`, `proc-simulator`, `ios-backup` | yes | none | none |

A kind with no resources on a system is found nowhere there: its places are none, and the
page doesn't mention it rather than say it couldn't be read. A kind found on a system where
the platform can't carry out its action is listed and not offered: the check of whether the
action can be done here finds a holding of type review on each of its resources, and the
scan says why.

## Opening a system, step by step

The platform says for each method whether it carries it out (`can`) and whether it brings
back what the method did (`can_back`); `Config::can` joins that with the two gates and the
trash. The platform has two gates. They are the system's, not the user's. The check of whether
the action can be done here, which applies to every resource, reads them, and what it finds
is a holding of type review ([model.md](model.md#5-holding)):

- **`can_change`** closes a whole system. While it does, `remove`, `stop`, `restore` and
  `run-policy` refuse and say why (`Config::only_looks`). The tests, which work in temp dirs
  on a made-up machine, still try all of it.
- **`ONLY_KINDS`** opens one kind at a time. A resource of a kind that isn't open is shown
  with the reason `not_here`, and stays. Empty means every kind is open.

These are not the user's switch for a kind (`skip_kinds`, [model.md](model.md#2-kind)). A
kind the user turns off is not listed at all; a kind the user turns on stays closed where
the system hasn't opened it.

On a new system the order is fixed, and each step waits for the one before on a real
machine, not only in tests:

1. **`scan` only.**
2. **Who works inside a folder** (`open_files`) passes its tests there, and a scan on a real
   machine is compared by hand with what the system's own tools say: sizes, processes,
   open folders.
3. **Moving to the Trash and bringing back**, with the system's trash (or sparekit's own).
4. **Kinds that come back by themselves** (build output, caches).
5. **Worktrees and the other kinds that hold work.**
6. **Stopping processes**, as far as the system can.

This is the order in [model.md](model.md#9-modules-adding-taking-out-keeping-testing); the
cases in [model.md](model.md#13-cases-the-model-must-hold) are the tests every system
passes.

## A machine with no trash

Approved by the owner on 2026-12-19. A server has no trash, and without one nothing that
"goes to the Trash" could ever be offered there. So where the system has no trash folder,
what would go to it goes to sparekit's own trash: the folder `held` in its data folder
(`held.rs`). It is how the platform carries out moving to the Trash there
([model.md](model.md#7-core)). A machine that has a trash never uses it.

- **Each removal gets a folder named by its time** (`<seconds>-<process>`), made at the
  removal and readable by its owner only. A scan makes nothing.
- **Everything else is as with a trash**: the same disk only (a resource on another disk has
  a holding of type review, `other_disk`, and is kept), the plan logged before the move, all
  of it or none of it, and `restore` moves it back.
- **After `hold_days` (30, never under 1) it is deleted.** This is the one place where
  sparekit deletes for good something that was the user's. It happens at the start of a
  removal, never in a scan. Deleted is only a real folder, directly in sparekit's own
  trash, whose name is a removal's and whose time has passed: never a link, a file, a folder
  under another name, or a time ahead of the clock. Each deletion is written to the log first, and
  one that can't be written isn't made.
- **The item says so**: "sparekit holds it for 30 days and then deletes it", in place of the
  Trash's line, in the scan and before the removal. The page says how much is held and for
  how many days, with a button that opens the folder.
- **`hold_days` is a rule like the others**, listed only on a machine that uses sparekit's
  own trash. Fewer days delete sooner, so on the page that change is saved only after the
  person says yes.
- **`sparekit held` lists it**: each removal's size, what is in it, and in how many days it
  is deleted. `sparekit held --empty` deletes all of it now, as emptying a trash does: only
  from a terminal, after a yes, each deletion logged first.

## The shared steps

Each is done on macOS first, with no change in what a scan says, and is needed by both
systems.

| # | Step | Why |
|---|---|---|
| S1 (done) | **Answers as values.** `processes`, `open_files`, `sockets` and `services` return `Process`, `Open`, `Socket` and pids; reading what `ps`, `lsof` and `launchctl` print happens inside `platform/macos.rs`, with its tests. | Linux has no `lsof` by default (*seen*) and its `ps` cuts a program's name to 15 characters; Windows has neither. |
| S2 (done) | **One form for a path.** `util::canon` gives the one form a path is compared in, `util::inside(path, folder)` is the one way to ask whether a path is in a folder, and a path is searched by its folders (`util::passes`), not as text. | On Windows `canonicalize` gives `\\?\C:\…`, git prints `C:/…`, and case doesn't count. |
| S3 (done) | **Places come from the platform.** `platform::place(home, "{caches}/pip")` and `platform::places(home)`. A test fails when another file names `Library/` or the Trash's folder. | Every place under the home folder is written once. |
| S4 (done) | **SQLite linked in** (`rusqlite`, bundled) in place of the `sqlite3` program: `sqlite.rs`. The tests build their databases the same way. | Neither Linux (*seen*) nor Windows has the program by default. |
| S5 (in part) | **Words by system.** The page is told which system it runs on (`system.os`), and is to pick "Trash", "Recycle Bin" or sparekit's own trash, and hide the kinds a system doesn't have. | |
| S6 | **A second made-up machine.** `tests/providers.rs` builds one machine laid out as a Mac. It gets a layout for each system, built from the places. | The only way to try every provider on a system no one has scanned yet. |
| S7 (Linux and macOS) | **CI on three systems.** | See "Checks" below. |

## Order between the systems

Linux first. It shares `platform/unix.rs` with macOS (a file's numbers, links, modes,
signals), its answers are files under `/proc`, and its first user is a machine no one sits
at, which is what `run-policy` was built for. Windows needs everything Linux needs, and
then three hard parts of its own: who works inside a folder, paths, and the Recycle Bin.

| Stage | What | Ends when |
|---|---|---|
| 1 (done) | S1 to S3 on macOS | the suite passes and a real scan says what it said before |
| 2 (done) | Linux answers, scan only | a real scan on a Linux machine, compared by hand with `du`, `ps` and `free` |
| 3 | S4 to S7 | CI green on macOS and Linux |
| 4 (done) | Linux removes and stops every kind, and brings back what its method lets come back | a person removes a worktree and stops a process at a terminal on a real machine |
| 5 | Windows answers, scan only | as stage 2 |
| 6 | Windows removes and brings back, method by method | a person removes a build folder to the Recycle Bin and brings it back on a real machine; stopping waits for its own step |
| 7 | The app on each system | Linux: a `.deb` today ([linux.md](linux.md#what-macos-has-and-linux-doesnt-yet)) |

## Decisions that are the owner's

- **Linux opens every kind** (2026-12-19): `ONLY_KINDS` is empty there.
- **A machine with no trash** (2026-12-19): sparekit's own trash, above.
- **Dependencies.** The core has four (`serde`, `serde_json`, `libc`, `rusqlite`);
  `rusqlite` was approved and added. `libc` is Unix's only; for Windows only,
  `windows-sys`, which `platform/windows.rs` calls the system through (approved
  21.12.2026, stage 9.1).
- **Asking on an X11 screen** (2026-12-19): [linux.md](linux.md#asking-a-person).
- **A process Windows protects** (2026-12-21): read in part, it leaves the folders alone
  ([windows.md](windows.md#who-works-inside-a-folder)).
- **Stopping a process on Windows**: proposed off ([windows.md](windows.md#stopping-a-process)).

## Checks

- **CI** (`.github/workflows/ci.yml`) runs the whole suite on Linux x86_64, Linux arm64,
  macOS and Windows on every push, and builds the app on Linux. The repo is public, so
  GitHub's runners cost nothing; every workflow still has `concurrency` and a time limit.
  On Windows a test whose scene is built with Unix modes, links or `sh`, or that removes
  what no method removes there yet, is Unix only, its file saying which step of stage 9
  brings it back.
- **The platform's own tests** run on every system where they can: `procfs.rs` reads a
  folder it is given, so its tests run on a made-up `/proc` anywhere.
- **What only a desktop shows** (the dialog, the app) is checked by hand before a version,
  per system: Linux's in [checks/linux](../checks/linux/README.md).
