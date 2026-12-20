# What Linux needs

The plan and its order are in [systems.md](systems.md). This is Linux's table: each
question `platform` asks, and its answer.

**On Linux sparekit does what it does on macOS**: it scans, removes, stops and brings
back every kind (the owner's word, 2026-12-19; `platform::ONLY_KINDS` is empty). What a
system hasn't opened yet would be shown with the reason `not_here`, and stay. Not on Linux:
the desktop app and its page, and what only macOS has (Xcode, simulators).
`platform/procfs.rs` reads `/proc` and has tests on a made-up
`/proc`; `platform/linux.rs` answers the rest. *seen* was looked at on a real machine or in
a container; *check* is an assumption.

Shared with macOS in `platform/unix.rs`: a file's numbers (`meta`), `symlink`, `private`,
`only_mine`, `path_of`, `pid_alive`, `uid`, `ADMIN`, `ask_to_end`, `one_form`, `inside`.

## What was tried, and what it showed

In a Debian 12 arm64 container (Rust's official image), as a plain user:

- The core, the CLI and the MCP server compile, and the whole suite passes (235 tests).
  Two tests are Xcode's and run on macOS only.
- A scan of two made-up repos and a pip cache: the three sizes are, to the byte, what
  `du --block-size=1` says; the repo a process stood in was kept for that process; and
  with no trash in the container, nothing was offered (`no_trash`). `remove` refused.
- A container has no `/etc/machine-id` unless it is given one, and then nothing may be
  removed on a scan's word: sparekit can't tell which computer the scan is of. That is the
  rule working, and the tests need a machine id to run.

Two things only Linux showed:

- **The kernel names a program by the file its links lead to.** A program installed as a
  link (`bin/claude` to a folder of versions) came out as the version's file, and wasn't
  known as an agent. Now the path it was started by counts, when that is a whole path to
  the same file. One started by a bare name found on `PATH` still comes out as the file
  the link leads to: such a session is shown and not offered.
- **What a removal frees** was unknown for every file. Now a file's allocated bytes count
  on file systems where files never share blocks; on btrfs, XFS, ZFS and bcachefs it stays
  unknown until shared blocks are asked about.

On a real machine (a Raspberry Pi 5 file server, Debian 12 arm64, ext4, as root), with the
program built in that container:

- A scan read all 267 processes `ps` lists, every user's, and the memory and swap numbers
  `free` gives, in a tenth of a second. The machine holds no code, so it found nothing.
- Two made-up repos and a pip cache in a folder of their own: the sizes are `du`'s to the
  byte, and the repo a process stood in was kept for that process.
- A server has no trash, so nothing was offered there. Since then such a machine has a
  holding folder ([design.md](design.md#a-machine-with-no-trash)), tried in the
  tests on both systems and not yet on that machine.
- Three processes in Docker containers stand, as the host reads them, in `/config`, `/`
  and `/app`: paths of the container's own view (*seen*).

Removal, on the same machine, of made-up repos in a folder of their own. A removal from
the command line needs a person at a terminal, so it ran as a server would: by a policy.

- Of three old repos, the policy removed the build folder of the one nobody stood in. The
  one a process stood in stayed, and so did the one a Docker container stood in through
  a mount.
- The folder went to the holding folder, readable by its owner only; git saw the repo as
  before; `restore` put it back, to the byte.
- Removed again and made to look 31 days old: a scan left it, and the next policy run
  deleted it, wrote that in the log, and the disk got those 30 MB back.

## Before anything more is removed or stopped on Linux

Known to be open, beyond trying it all on a real machine:

- **How busy a process is**: answered. Its processor time is read twice, half a second
  or more apart, and `cpu` is what it did between (*seen*: a made-up busy process read
  102%, where `ps` said 98.9%, and an idle one 0).
- **Which programs are the system's own**: answered, in `platform::SYSTEM_PROGRAMS`
  (`/usr/lib`, `/usr/libexec`, `/usr/sbin`, `/snap` and the like; not `/usr/bin`,
  `/usr/local` or `/opt`, where `node` and `python` live). A process in a container is
  never offered. *seen*: a scan as root of a server with 220 processes of its own and 47
  in containers offered none.
- **The desktop's trash**: a thing moved into `Trash/files` gets its `.trashinfo` note,
  and loses it when it comes back. Tried in the tests only: no desktop was at hand.
- **Removing a worktree and stopping a process were not carried out on a real machine**:
  both need a person at a terminal. Their dry runs were: of three made-up worktrees, the
  merged one would go, the one with an unsaved file and the one a process stood in stay;
  of two made-up dev servers, both stay (young, and one busy).
- **A process in a container** names files as the container sees them. Answered: for a
  process in another mount namespace, its `mountinfo` and this machine's say where the
  file is here, and that path is what counts (*seen*: a container standing in a repo
  mounted into it kept that repo). A path in the container's own file system stays as it
  was read. Not tried: a container run without root, and one in another machine's VM.
- **`XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and `XDG_DATA_HOME`** are read: `{app}`,
  `{caches}` and `{data}` are where they say, when that is a whole path.
- **Yarn's cache** is found by its Linux name, `~/.cache/yarn`.
- **Texts**: what a scan says it read names `/proc`, not `lsof`. The page's own texts
  still say `lsof`: they are for the app, which isn't on Linux.
- **Getting it**: a version tag builds one statically linked file for each of x86_64 and
  arm64 and attaches them to the release (`.github/workflows/release.yml`). The arm64
  file was built in a container and ran on the real machine, the MCP server too. No
  version was tagged yet, so there is nothing to download.
- **CI** runs the suite on Linux x86_64, Linux arm64 and macOS on every push
  (`.github/workflows/ci.yml`). Written, and not yet run: nothing was pushed.

## The one that decides safety: who works inside a folder

`/proc/<pid>/cwd` is a link to each process's working folder, and `/proc/<pid>/fd/` holds a
link for each open file (*seen*). They are read directly: `lsof` is not installed by
default (*seen*).

- A process of another user can't be read without root. It is counted, and reported as
  not read, as `lsof` does on macOS. On a machine where `/proc` hides other users'
  processes (`hidepid`), they aren't even counted: the scan says it saw only its own user's.
- A process inside a container shows a path in the container's own view: `procfs` turns
  it into this machine's by the two `mountinfo` files (`host_path`).
- The rule stays: if `/proc` can't be read, nothing is removable.

## The answers

| Question | macOS today | Linux |
|---|---|---|
| `processes` | `ps` | `/proc/<pid>/stat` (parent, start, CPU time, terminal), `status` (user), `exe` (the program's path), `cmdline` |
| `open_files` | `lsof` | `/proc/<pid>/cwd`, `/proc/<pid>/fd/*` |
| `sockets` | `lsof -iTCP` | `/proc/net/tcp` and `tcp6` give the socket's inode; the process is the one with `socket:[inode]` among its `fd` links |
| `services` | `launchctl list` | a process whose `/proc/<pid>/cgroup` names a `.service` unit is kept running by systemd (*check* user units) |
| `memory(pid)` | `proc_pid_rusage` for the resident size; what `top` says is compressed | `Rss` and `Swap` of `/proc/<pid>/smaps_rollup` (*seen*); `VmRSS` and `VmSwap` of `status` when it can't be read |
| `memory_now` | `host_statistics64` | `/proc/meminfo`: total `MemTotal`; free `MemFree`; cached `Cached + Buffers + SReclaimable − Shmem`; used the rest; swap `SwapTotal − SwapFree`; compressed `Zswap`, 0 without it. Pressure from `/proc/pressure/memory` (*seen*), with thresholds to be decided, or left empty |
| `memory_of_all` | `ps` resident size and `top -l 1 -stats pid,cmprs` (compressed and swapped together, size before compression), every user's processes | `memory(pid)` of every pid in `/proc`: RAM and swap; nothing per process for zswap |
| `disk_bytes` | `statfs` | `statvfs`: `f_bavail × f_frsize`, `f_blocks × f_frsize` |
| `list_in_full` | `getattrlistbulk` | none: one file at a time (answered) |
| `private_bytes` | APFS private size | the file's allocated bytes where files never share blocks (ext4, overlayfs, tmpfs); none on btrfs, XFS, ZFS and bcachefs, where `FIEMAP` marks shared extents (*check*) |
| `computer` | `gethostuuid` | `/etc/machine-id`, 32 hex digits (*seen*) |
| `os_version` | `sw_vers` | `VERSION_ID` of `/etc/os-release` |
| `state_dir` | `~/Library/Application Support/sparekit` | `$XDG_STATE_HOME/sparekit`, else `~/.local/state/sparekit` |
| `plist` | `plutil` | not asked: no Xcode |
| `local_snapshots` | `tmutil` | 0. btrfs and Timeshift snapshots hold space the same way: later |
| `alert` | `osascript` | `zenity`, when there is a screen and it is installed; otherwise it refuses, and a person answers in the terminal |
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
- no trash: what a policy removes waits in sparekit's holding folder for `hold_days`,
  and is then deleted. Only what is on the home folder's disk can go there: a repo on
  another disk is kept (`other_disk`);
- a slow disk: a first scan may take minutes. Measure before changing anything.

## Tests

The suite builds its cases with `touch`, `cp` and `sleep`, which Linux has. Two tests use
APFS clones and stay macOS only. What is new: `platform/linux.rs` reads `/proc` through a
root it is given, so its tests run on a made-up `/proc` in a temp dir, on any system.

## What macOS has and Linux doesn't yet

From the command line and through an agent, Linux is as macOS: the same commands, rules,
reasons, log and restore. What is missing, in the order it is being built:

1. **The app.** The same code as on macOS: a window on the page, a tray icon, the scans
   on a timer. The release workflow builds it and packs it as `sparekit-app_*.deb`. Tried
   on Ubuntu 26.04 (GNOME on Wayland), installed with `apt` from that package: the window
   and the tray icon show, the button opens the dialog of 2, a build folder was removed and
   a rule was changed, each after its dialog. Once, after the system updated itself and
   before it was restarted, the window was black until `WEBKIT_DISABLE_DMABUF_RENDERER=1`
   was set; after the restart it wasn't needed. No AppImage yet: it is built in a later
   step.
2. **Asking under KDE.** The dialog is `zenity`
   ([design.md](design.md#asking-on-linux)). KDE's `kdialog` was tried (22.12, on a made-up
   screen) and can't be used: in each of its forms (`--yesno`, `--warningyesno`,
   `--warningcontinuecancel`, `--warningyesnocancel`) Return presses the button that does
   it, and no option changes that. Turning the buttons round doesn't help: a `kdialog` that
   fails to start also ends with 1, the code of its other button. On KDE with no `zenity`
   installed, an agent's removal refuses and the person answers in a terminal.
3. **A developer's machine.** On the Ubuntu desktop of 1, at a terminal: a worktree was
   removed (its branch and commit stayed, and it can be restored), a process working in a
   repo kept that repo's build folder, and a dev server left behind by a closed terminal
   was found, kept while younger than the rule, and stopped once it was older: the
   process ended, its port was free, and the build folder it had kept was offered. Not
   seen yet: the desktop's trash in its file manager (a new Ubuntu has no trash folder until something
   is thrown away, so sparekit held what it removed itself), where Claude Code, Codex and
   Cursor keep their data on Linux, tools' versions and AI models.
4. **A package manager's own list.** `install.sh` and a `.deb` are on each release; no
   apt repository, Homebrew formula or update by itself yet.

## What it is built and tried on

The dialog, the app and the reason `kdialog` isn't used are checked on a screen in a
container by [checks/linux](../checks/linux/README.md), from the packages a release
carries. They are run by hand before a version.

1. A Linux container on the developer's Mac, for every change: compile and the whole suite.
2. A real machine, for what a container can't show: other users' processes, a real disk,
   systemd, a desktop's trash.

Both 64-bit ARM and x86-64 are built. *check* 32-bit ARM, if a board runs it: file sizes
and times are 64-bit in the code, the system's own types are not.
