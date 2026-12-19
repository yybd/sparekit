# Other systems: the plan

sparekit runs on macOS only. This is the plan for Linux and Windows: what is shared, what
each needs, in what order, and what has to be true before anything is removed there.
[linux.md](linux.md) and [windows.md](windows.md) hold each system's table.

**Step 0 and the shared steps S1 to S3 are built**, on macOS. Linux scans in a container and on one real machine (a Raspberry Pi file server). Rows marked *check* are assumptions to verify on a
real machine first; rows marked *seen* were looked at on one (an Ubuntu 24.04 arm64
container, and a Windows 11 ARM64 virtual machine).

## What carries over, and what doesn't

The core's four parts carry over as they are: the closed lists, the four questions, the
verdict, and removing by method. So do the git logic, the page, the MCP protocol, the scan
file and the log.

What doesn't is in three places, and only these:

1. **The platform** (`platform/`): every question asked of the system: 31 answers today.
2. **Places**: where each provider and holder looks (a cache's folder, the Trash, an
   agent's folder). Today they are written where they are used.
3. **Words**: texts that name the Trash, the Finder or Xcode.

## Step 0: the system is asked from one folder (done)

No file outside `platform/` names a system, calls one or runs one of its programs; a test
fails when one does. So the compiler lists what a system hasn't answered:

```bash
cargo check -p sparekit-core --target aarch64-pc-windows-msvc
```

Before this step that printed 50 errors in 11 files. Now every error is a missing answer in
`platform`, and the list is the work.

## The shared steps, in order

Each is done on macOS first, with no change in what a scan says, and is needed by both
systems.

| # | Step | Why it comes first |
|---|---|---|
| S1 (done) | **Answers as values, not as a program's text.** `processes()`, `open_files()`, `sockets()` and `services()` return values (`Process`, `Open`, `Socket`, pids); reading what `ps`, `lsof` and `launchctl` print happens inside `platform/macos.rs`, with its tests. | Linux has no `lsof` by default (*seen*) and its `ps` cuts a program's name to 15 characters; Windows has neither. A second system can't print another system's text. |
| S2 (done) | **One form for a path.** `util::canon` gives the one form a path is compared in, `util::inside(path, folder)` is the one way to ask whether a path is in a folder (20 places asked `starts_with` themselves), and a path is searched by its folders (`util::passes`), not as text. On macOS and Linux they say what they said. | On Windows `canonicalize` gives `\\?\C:\…`, git prints `C:/…`, and case doesn't count. **A missed match means a folder in use looks free.** |
| S3 (done) | **Places come from the platform.** `platform::place(home, "{caches}/pip")` turns `{app}`, `{caches}` and `{data}` into where this system keeps them, and `platform::places(home)` gives what only this system has: the trash, Xcode, the Android SDK, its virtual machines, its tools' caches, where people keep their work. A test fails when another file names `Library/` or the Trash's folder. | 43 lines named a folder under the home folder. |
| S4 (done) | **SQLite linked in** (`rusqlite`, bundled), in place of the `sqlite3` program: `sqlite.rs`. The tests build their databases the same way. | Neither Linux (*seen*) nor Windows has the program by default. One way to read on all three is one way to test. |
| S5 | **Words by system.** The scan says which system it ran on; the page picks "Trash" or "Recycle Bin", and hides what a system doesn't have rather than saying it couldn't be read. | |
| S6 | **A second made-up machine.** `tests/providers.rs` builds one machine laid out as a Mac. It gets a second layout for each system, built from the places table. | The only way to try every provider on a system no one has scanned yet. |
| S7 (Linux and macOS) | **CI on three systems.** The repo is public, so GitHub's Linux, Windows and macOS runners are free. Every workflow still has `concurrency` and a time limit. | |

## The gate: scan first, remove last

On a new system the order is fixed, and each step waits for the one before on a real
machine, not only in tests:

1. **`scan` only.** `remove`, `stop`, `restore` and `run-policy` refuse, and say why (`Config::only_looks`). The tests, which work in temp dirs with a made-up machine, still try all of it.
   After it, kinds open one at a time (`platform::ONLY_KINDS`): one that isn't open is shown with the reason `not_here`, and stays.
2. **Who works inside a folder** passes its tests there, and a scan on a real machine is
   compared by hand with what the system's own tools say (sizes, processes, open folders).
3. **Kinds that come back by themselves** (build output, caches), to the system's trash.
4. **Worktrees**, last.

The rule that already holds on macOS decides the rest: when a check can't run, nothing is
removable.

## Order between the systems

Linux first. It shares `unix.rs` with macOS (a file's numbers, links, modes, signals), its
answers are files under `/proc`, and its first user is a machine no one sits at, which is
what `run-policy` was built for. Windows needs everything Linux needs, and then the three
hard parts of its own: who works inside a folder, paths, and the Recycle Bin.

| Stage | What | Ends when |
|---|---|---|
| 1 (done) | S1, S2, S3 on macOS | the suite passes and a real scan says what it said before |
| 2 (done) | Linux answers ([linux.md](linux.md)), scan only. It compiles, the whole suite passes, and a scan matches `du`, `ps` and `free` in a container and on a real machine | a real scan on a Linux machine, compared by hand |
| 3 | S4, S5, S6, S7 | CI green on macOS and Linux |
| 4 (open) | Linux removes, stops and brings back every kind. Build folders were removed and restored on a real machine by a policy; worktrees and processes went as far as their dry runs there | a person removes a worktree and stops a process at a terminal, on a real machine |
| 5 | Windows answers ([windows.md](windows.md)), scan only | as stage 2 |
| 6 | Windows removes | as stage 4 |
| 7 | The app on each system | |

## Decisions that are the owner's

- **One more dependency**: `windows-sys`, on Windows only. `rusqlite` (bundled SQLite) was
  approved and added; the core has four (`serde`, `serde_json`, `libc`, `rusqlite`).
- **A machine with no trash**: decided on 2026-12-19, and built. sparekit holds what it
  removes in a folder of its own and deletes it after `hold_days`
  ([design.md](design.md#a-machine-with-no-trash)).
- **Stopping a process on Windows.** There is no way to ask a program without a window to
  end: the only call ends it at once, which sparekit never does. Proposed: `stop` stays off
  on Windows.
