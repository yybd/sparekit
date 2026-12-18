# What Linux needs

The plan and its order are in [systems.md](systems.md). This is Linux's table: each
question `platform` asks, and its answer.

**Written, and not yet run on Linux.** `platform/procfs.rs` reads `/proc` and has tests on
a made-up `/proc`, which pass on macOS; `platform/linux.rs` answers the rest. Neither has
been compiled for Linux or run on a Linux machine, so on Linux sparekit refuses to remove,
stop, restore or run a policy (`platform::can_change`): it only scans. *seen* was looked
at in an Ubuntu 24.04 arm64 container; *check* is an assumption.

Shared with macOS in `platform/unix.rs`: a file's numbers (`meta`), `symlink`, `private`,
`only_mine`, `path_of`, `pid_alive`, `uid`, `ADMIN`, `ask_to_end`, `one_form`, `inside`,
and `sqlite_rows` (the `sqlite3` program, where it is installed).

## Before anything is removed or stopped on Linux

Known to be open, beyond trying it all on a real machine:

- **How busy a process is.** `cpu` is the share of a processor over the process's whole
  life, as Linux's `ps` counts it; on macOS it is how busy it is now. A process that sat
  idle for days and started working a minute ago reads as idle. `stop` must not open on
  Linux until this is two readings a moment apart.
- **A process in a container** shows a path in the container's own view (*check*).
- **`XDG_CACHE_HOME` and `XDG_CONFIG_HOME`** aren't read: `{caches}` is `~/.cache` and
  `{app}` is `~/.config`.
- **Yarn's cache** is `~/.cache/yarn` on Linux, and the shared table looks for
  `{caches}/Yarn`: it isn't found.

## The one that decides safety: who works inside a folder

`/proc/<pid>/cwd` is a link to each process's working folder, and `/proc/<pid>/fd/` holds a
link for each open file (*seen*). They are read directly: `lsof` is not installed by
default (*seen*).

- A process of another user can't be read without root. It is counted, and reported as
  not read, as `lsof` does on macOS. On a machine where `/proc` hides other users'
  processes (`hidepid`), they aren't even counted: the scan says it saw only its own user's.
- A process inside a container shows a path in the container's own view. *check* what
  `/proc/<pid>/cwd` reads as from outside, and whether `/proc/<pid>/root` is needed.
- The rule stays: if `/proc` can't be read, nothing is removable.

## The answers

| Question | macOS today | Linux |
|---|---|---|
| `processes` | `ps` | `/proc/<pid>/stat` (parent, start, CPU time, terminal), `status` (user), `exe` (the program's path), `cmdline` |
| `open_files` | `lsof` | `/proc/<pid>/cwd`, `/proc/<pid>/fd/*` |
| `sockets` | `lsof -iTCP` | `/proc/net/tcp` and `tcp6` give the socket's inode; the process is the one with `socket:[inode]` among its `fd` links |
| `services` | `launchctl list` | a process whose `/proc/<pid>/cgroup` names a `.service` unit is kept running by systemd (*check* user units) |
| `memory(pid)` | `proc_pid_rusage` | `Rss` and `Swap` of `/proc/<pid>/smaps_rollup` (*seen*); `VmRSS` and `VmSwap` of `status` when it can't be read |
| `memory_now` | `host_statistics64` | `/proc/meminfo`: total `MemTotal`; free `MemFree`; cached `Cached + Buffers + SReclaimable − Shmem`; used the rest; swap `SwapTotal − SwapFree`; compressed `Zswap`, 0 without it. Pressure from `/proc/pressure/memory` (*seen*), with thresholds to be decided, or left empty |
| `disk_bytes` | `statfs` | `statvfs`: `f_bavail × f_frsize`, `f_blocks × f_frsize` |
| `list_in_full` | `getattrlistbulk` | none: one file at a time (answered) |
| `private_bytes` | APFS private size | none at first, so what a removal frees is a lower bound (answered). ext4 shares no blocks; on btrfs and XFS, `FIEMAP` marks shared extents (*check*) |
| `computer` | `gethostuuid` | `/etc/machine-id`, 32 hex digits (*seen*) |
| `os_version` | `sw_vers` | `VERSION_ID` of `/etc/os-release` |
| `state_dir` | `~/Library/Application Support/sparekit` | `$XDG_STATE_HOME/sparekit`, else `~/.local/state/sparekit` |
| `sqlite_rows` | the `sqlite3` program | not installed by default (*seen*): S4 |
| `plist` | `plutil` | not asked: no Xcode |
| `local_snapshots` | `tmutil` | 0. btrfs and Timeshift snapshots hold space the same way: later |
| `alert` | `osascript` | it refuses, for now: a person answers in the terminal. Later `zenity` or `kdialog`, when there is a screen and one is installed |
| `show` | `open` | `xdg-open` |

## Places

| Today | On Linux |
|---|---|
| `~/.Trash` | `$XDG_DATA_HOME/Trash` (else `~/.local/share/Trash`): the folder goes into `files/`, and a `.trashinfo` file in `info/` says where it came from, so the file manager can restore it too. On another volume, `<top>/.Trash-<uid>`. A machine with no desktop has no trash: the resource is kept (`no_trash`), by the existing rule |
| `~/Library/Caches/…` per package tool | npm `~/.npm`, pip `~/.cache/pip`, uv `~/.cache/uv`, Yarn `~/.cache/yarn`, pnpm `~/.local/share/pnpm/store`; Go, Gradle and Cargo under the home folder as today (*check* each, and each tool's own "where is your cache" command) |
| Xcode's build data, simulators, CocoaPods | none: the providers are off, and the page doesn't mention them |
| Homebrew's cache | `~/.cache/Homebrew` where Homebrew is installed |
| Android SDK, `~/Library/Android/sdk` | `~/Android/Sdk`; emulators in `~/.android/avd` as today |
| VMs: Colima, Lima, Docker, OrbStack, Podman | Podman's `~/.local/share/containers`, libvirt's images, Lima. Docker's own folder belongs to root: shown only when it can be read. Shown only, as today |
| AI models | Ollama, Hugging Face and the rest keep the same folders under the home folder (*check*) |
| Claude Code, Codex, Cursor | `~/.claude`, `~/.codex` as today; Cursor and other desktop programs under `~/.config` (*check* each) |
| Claude's desktop app | none on Linux |

## The machine no one sits at

A Linux server or a small board is the case `run-policy` was built for. There:

- no dialog and no page: the CLI and the policy only;
- no trash, so only what the policy's kinds can do without one. Today every one of them
  goes to the Trash, so **on such a machine a policy removes nothing** until the decision
  in [systems.md](systems.md) about a machine with no trash is made;
- a slow disk: a first scan may take minutes. Measure before changing anything.

## Tests

The suite builds its cases with `touch`, `cp` and `sleep`, which Linux has. Two tests use
APFS clones and stay macOS only. What is new: `platform/linux.rs` reads `/proc` through a
root it is given, so its tests run on a made-up `/proc` in a temp dir, on any system.

## What it is built and tried on

1. A Linux container on the developer's Mac, for every change: compile and the whole suite.
2. A real machine, for what a container can't show: other users' processes, a real disk,
   systemd, a desktop's trash.

Both 64-bit ARM and x86-64 are built. *check* 32-bit ARM, if a board runs it: file sizes
and times are 64-bit in the code, the system's own types are not.
