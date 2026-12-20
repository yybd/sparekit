# Other systems: the plan

All of sparekit runs on macOS. Linux scans, removes, stops and brings back every kind from
the command line, through an agent and in the app. Windows has nothing built. This page is
what is the same on every system, what differs, and the order a system is opened in.
[linux.md](linux.md) and [windows.md](windows.md) hold each system's detail.

On those pages, *seen* was looked at on a real machine or in a container, and *check* is an
assumption to verify on a real machine first.

## What is the same, and what differs

The model ([model.md](model.md)) is the same on every system: resources and their keys,
kinds and the holdings they declare, the general holder, holders, claims, and the core,
which gathers every holding, decides and is the only part that removes. So are the closed
lists of actions and methods, the git logic, the page, the MCP protocol, the scan file and
the log.

What differs is in three places, and only these:

1. **The platform** (`platform/`): every question asked of the system. It answers and
   decides nothing.
2. **Places**: where providers find resources and where holders read records. Each is
   written once, with a token (`{app}`, `{caches}`, `{data}`) or in `places`, and the
   platform says where it is on this system.
3. **Words**: texts that name the Trash, the Finder or Xcode.

From these follow the two things a system changes for a kind: **whether it has resources
there** (no Xcode, no simulators), and **whether its action has a method there** (no
trash, no way to ask a process to end).

## The platform boundary

No file outside `platform/` names a system, calls one or runs one of its programs, and a
test fails when one does (`the_system_is_asked_from_one_place`). Every system gives the
same functions and constants by the same names; the table of them is at the top of
`platform/mod.rs`, and the format is in [providers.md](providers.md). A tool that is
someone else's (`git`, `xcrun simctl`, `rustup`) is not the system: it is run by the code
that knows it. What is the same on every system (`sqlite.rs`, `held.rs`) is outside the
folder.

A new system is one file in `platform/`, a few lines in `mod.rs`, and an answer to each
question. The compiler lists what it hasn't answered:

```bash
cargo check -p sparekit-core --target aarch64-pc-windows-msvc
```

**"None" is an answer.** `list_in_full` gives none on Linux, and the core reads one file at
a time. `trash` is none where there is no trash, and the holding folder takes its place.

## What each holding needs from a system

A holding is checked by the one who declares it ([model.md](model.md#who-checks-each-holding)).
On another system, what changes is the platform answer the check rests on.

| Holding | Checked by | Rests on |
|---|---|---|
| A file open in it (general holder) | the core | `open_files` |
| A process runs from it, or works in it (general check) | the core | `open_files`, `processes` |
| Used in the last N days (general check) | the core | `meta`: a file's times |
| "Always keep", a claim (general holder) | the core | `one_form`, `inside`: a path's one form |
| A terminal, a parent that still runs, an open connection, a service of the system (a kind's own) | the provider | `processes`, `sockets`, `services` |
| A conversation open in a folder, a session that runs (a holder's) | the holder reads its records; the core applies them | places, and `processes` |

**What can't be read is an unknown holding, on every system.** When `open_files` can't
answer, every resource with a place on the disk has an unknown holding, and nothing is
removed. A holder's records that are there and can't be read are an unknown holding on
everything they could name. A system that answers a question wrongly is worse than one
that doesn't answer: the core sees an answer that was read and found nothing. So
`open_files` is the answer each system must get right first, and `inside` the second:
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
page doesn't mention it rather than say it couldn't be read. A kind found on a system
whose action has no method there is listed and not offered, and the scan says why.

## Opening a system, step by step

The platform has two gates, and they are the system's, not the user's:

- **`can_change`** closes a whole system. While it does, `remove`, `stop`, `restore` and
  `run-policy` refuse and say why (`Config::only_looks`). The tests, which work in temp dirs
  on a made-up machine, still try all of it.
- **`ONLY_KINDS`** opens one kind at a time. A kind that isn't open is shown with the reason
  `not_here`, and stays. Empty means every kind is open.

These are not the user's switch for a kind (`skip_kinds`, [model.md](model.md#turning-a-kind-off)):
a kind the user turns on stays closed where the system hasn't opened it.

On a new system the order is fixed, and each step waits for the one before on a real
machine, not only in tests:

1. **`scan` only.**
2. **Who works inside a folder** (`open_files`) passes its tests there, and a scan on a real
   machine is compared by hand with what the system's own tools say: sizes, processes,
   open folders.
3. **Kinds that come back by themselves** (build output, caches), to the system's trash.
4. **Worktrees**, last.

## A machine with no trash

Approved by the owner on 2026-12-19. A server has no trash, and without one nothing that
"goes to the Trash" could ever be offered there. So where the system has no trash folder,
what would go to it goes to a folder of sparekit's own, `held` in its data folder
(`held.rs`). A machine that has a trash never uses it.

- **Each removal gets a folder named by its time** (`<seconds>-<process>`), made at the
  removal and readable by its owner only. A scan makes nothing.
- **Everything else is as with a trash**: the same disk only (a resource on another disk is
  kept, `other_disk`), the plan logged before the move, all of it or none of it, and
  `restore` moves it back.
- **After `hold_days` (30, never under 1) it is deleted.** This is the one place where
  sparekit deletes for good something that was the user's. It happens at the start of a
  removal, never in a scan. Deleted is only a real folder, directly in the holding folder,
  whose name is a removal's and whose time has passed: never a link, a file, a folder under
  another name, or a time ahead of the clock. Each deletion is written to the log first, and
  one that can't be written isn't made.
- **The item says so**: "sparekit holds it for 30 days and then deletes it", in place of the
  Trash's line, in the scan and before the removal. The page says how much is held and for
  how many days, with a button that opens the folder.
- **`hold_days` is a rule like the others**, listed only on a machine that uses the holding folder. Fewer days
  delete sooner, so on the page that change is saved only after the person says yes.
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
| S5 (in part) | **Words by system.** The page is told which system it runs on (`system.os`), and is to pick "Trash", "Recycle Bin" or the holding folder, and hide the kinds a system doesn't have. | |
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
| 4 (done) | Linux removes, stops and brings back every kind | a person removes a worktree and stops a process at a terminal on a real machine |
| 5 | Windows answers, scan only | as stage 2 |
| 6 | Windows removes | as stage 4 |
| 7 | The app on each system | Linux: a `.deb` today ([linux.md](linux.md#what-macos-has-and-linux-doesnt-yet)) |

## Decisions that are the owner's

- **Linux opens every kind** (2026-12-19): `ONLY_KINDS` is empty there.
- **A machine with no trash** (2026-12-19): the holding folder, above.
- **Dependencies.** The core has four (`serde`, `serde_json`, `libc`, `rusqlite`);
  `rusqlite` was approved and added. One more is proposed for Windows only: `windows-sys`.
- **Asking on an X11 screen** (2026-12-19): [linux.md](linux.md#asking-a-person).
- **Stopping a process on Windows**: proposed off ([windows.md](windows.md#stopping-a-process)).

## Checks

- **CI** (`.github/workflows/ci.yml`) runs the whole suite on Linux x86_64, Linux arm64 and
  macOS on every push, and builds the app on Linux. The repo is public, so GitHub's
  runners cost nothing; every workflow still has `concurrency` and a time limit. Windows is
  added when its answers start.
- **The platform's own tests** run on every system where they can: `procfs.rs` reads a
  folder it is given, so its tests run on a made-up `/proc` anywhere.
- **What only a desktop shows** (the dialog, the app) is checked by hand before a version,
  per system: Linux's in [checks/linux](../checks/linux/README.md).
