# Linux

*English · [עברית](he/linux.md)*

What is the same on every system, and the order a system is opened in, are in
[systems.md](systems.md). This page is how Linux answers.

**On Linux sparekit does what it does on macOS**: it scans, removes and stops every kind
(the owner's word, 2026-12-19; `platform::ONLY_KINDS` is empty), and brings back what a
method lets come back (what went to the trash or to sparekit's own trash, and worktrees;
not what a vendor's tool deleted, nor a stopped process), from the
command line, through an agent, by a policy and in the app. Not on Linux: what only macOS
has (Xcode, simulators, iPhone backups, the Claude app).

That the platform can stop a process is not that a given one may be stopped: that is the
checks'. A quiet session of the Claude app may be stopped only where the app runs, so never
on Linux.

The platform ([model.md](model.md#7-core)) is how sparekit looks and acts on each system.
`platform/procfs.rs` reads a folder shaped like `/proc`, and has tests on a made-up one;
`platform/linux.rs` points it at the real one and answers the rest. Shared with macOS in
`platform/unix.rs`: `meta`, `symlink`, `private`, `only_mine`, `path_of`, `pid_alive`,
`uid`, `ADMIN`, `ask_to_end` (`SIGTERM`), `one_form`, `inside`.

## Who works inside a folder

This answer decides safety. Two checks rest on it ([model.md](model.md#4-check)): "a file
open in it", which applies to every resource, and "a process runs from it", which the kinds
choose. It is read from `/proc` directly: `lsof` is not installed by default (*seen*).

- **For each process**: `/proc/<pid>/cwd` (its working folder), `exe` (its program),
  `fd/*` (each open file) and `maps` (each file mapped into memory). Files under `/usr/lib`,
  `/lib`, `/dev`, `/proc`, `/sys` and `memfd:` are left out, except as a working folder. A
  file deleted while open is no one's folder.
- **Another user's process** can't be read without root. It is still listed by the name
  the kernel gives it, and the scan reports that its files were not read, as `lsof` does on
  macOS. Where `/proc` hides other users' processes (`hidepid`), they aren't even listed:
  the scan says it saw only its own user's.
- **A process in a container** names files as the container sees them. For a process in
  another mount namespace, its `mountinfo` and this machine's say where the file is here
  (`host_path`), and that path is what counts (*seen*: a container standing in a repo
  mounted into it kept that repo). A path in the container's own file system stays as it
  was read (*seen*: `/config`, `/`, `/app`). Not tried: a container run without root, and
  one in another machine's VM.
- **If not one process's working folder can be read**, `open_files` fails, and every
  resource with a place on the disk has an unknown holding.
- **A process of the user's read in part** (its working folder, its `fd` folder, or
  neither) is a partial answer: every resource with a place on the disk has an unknown
  holding, and the scan names the process. **Except the system's own** (the owner's word,
  21.12.2026): the user's service manager, `systemd --user`, holds a capability the user
  hasn't, and its PAM helper `(sd-pam)` is kept from the user, so on every systemd desktop
  neither can be read whole and every folder would be unknown. A process whose program is
  in `/usr/lib/systemd/`, `/lib/systemd/`, `/usr/libexec/`, `/usr/sbin/` or `/sbin/`, or the
  `(sd-pam)` such a one started, leaves the folders alone, and what of it can be read
  still is. Its program is read from its command line, which a process can change; a
  setuid program of the user's (`sudo`) is not the system's, and still keeps every folder.
- **A process that is exiting** has let go of its folder and files while it still shows as
  running. One that can't be read is looked at again for a tenth of a second: if it ends
  in that time it holds nothing, and if it is still there and still unreadable it holds as
  above.

## Processes

- **The list** is every numbered folder in `/proc`: `stat` (parent, start, processor time,
  terminal, state), `status` (user), `exe` (the program's path), `cmdline`. If `/proc` can't
  be read, or lists no processes, `processes` fails.
- **A process's key** is its pid and its start: the system's boot time (`btime` in
  `/proc/stat`) and its start in ticks. No other process ever has both.
- **The program's name.** The kernel names a program by the file its links lead to: a
  program installed as a link (`bin/claude` to a folder of versions) comes out as the
  version's file, and a holder that tells its processes by their program wouldn't know it.
  So the path it was started by counts, when that is a whole path to the same file. One
  started by a bare name found on `PATH` still comes out as the file the link leads to:
  such a session is shown and not offered.
- **How busy it is**: its processor time is read twice, half a second or more apart, and
  `cpu` is what it did between, so a process that idled for days and works now is busy
  (*seen*: a busy process read 102% where `ps` said 98.9%, an idle one 0).
- **The system's own programs** (`SYSTEM_PROGRAMS`): under `/usr/lib`, `/usr/lib64`,
  `/usr/libexec`, `/usr/sbin`, `/sbin`, `/lib`, `/lib64`, `/usr/share`, `/snap`, `/var/lib`.
  Not `/usr/bin`, `/usr/local` or `/opt`: `node` and `python` live there. One of these,
  left with no parent, isn't something a developer forgot.
- **Where apps are installed** (`APP_FOLDERS`): `/opt`, `/snap`, `/usr/share`, `/usr/lib`.
  An app standing in its own folder isn't working on a project.
- **A process in a container is never offered** (`contained`): its files and its parents
  are another system's. *seen*: a scan as root of a server with 220 processes of its own and
  47 in containers offered none.
- **A service of the system**: a process whose `/proc/<pid>/cgroup` names a `.service`
  unit is kept running by systemd. If no process is in one, `services` fails and no one can
  say (*check* user units).
- **Asking a process to end** is `SIGTERM`, as on macOS.

## The answers

| Question | Linux | macOS, for comparison |
|---|---|---|
| `processes` | `/proc/<pid>/stat`, `status`, `exe`, `cmdline`, read twice for `cpu` | `ps` |
| `open_files` | `/proc/<pid>/cwd`, `exe`, `fd/*`, `maps` | `lsof` |
| `sockets` | `/proc/net/tcp` and `tcp6` give each socket's inode; the process is the one with `socket:[inode]` among its `fd` links | `lsof -iTCP` |
| `services` | `/proc/<pid>/cgroup` names a `.service` unit | `launchctl list` |
| `memory(pid)` | `Rss` and `Swap` of `/proc/<pid>/smaps_rollup` (*seen*); `VmRSS` and `VmSwap` of `status` when it can't be read | `proc_pid_rusage` |
| `memory_now` | `/proc/meminfo`: total `MemTotal`; free `MemFree`; cached `Cached + Buffers + SReclaimable − Shmem`; used the rest; compressed `Zswap`, 0 without it; swap `SwapTotal − SwapFree`. Pressure is left empty | `host_statistics64` |
| `memory_of_all` | `memory(pid)` of every pid: what each takes in RAM and in swap; nothing per process for zswap | `ps` and `top` |
| `disk_bytes` | `statvfs`: `f_bavail × f_frsize`, `f_blocks × f_frsize` | `statfs` |
| `list_in_full` | none: one file at a time | `getattrlistbulk` |
| `private_bytes` | the file's allocated bytes where files never share blocks (ext4, overlayfs, tmpfs); none on btrfs, XFS, ZFS and bcachefs, by `statfs`'s `f_type`, so what a removal frees stays unknown there until shared extents are asked about (`FIEMAP`, *check*) | APFS private size |
| `computer` | `/etc/machine-id`, 32 hex digits (*seen*) | `gethostuuid` |
| `os_version` | `VERSION_ID` of `/etc/os-release` | `sw_vers` |
| `state_dir` | `$XDG_STATE_HOME/sparekit`, else `~/.local/state/sparekit` | `~/Library/Application Support/sparekit` |
| `temp` | `/tmp` | |
| `alert`, `has_alert` | `/usr/bin/zenity`: [below](#asking-a-person) | `osascript` |
| `show`, `open` | `xdg-open` | `open` |
| `copy` | `wl-copy` under Wayland, else `xclip`, then `xsel` | |
| `plist` | none: no Xcode | `plutil` |
| `local_snapshots` | 0. btrfs and Timeshift snapshots keep deleted files' space as Time Machine's do: not counted yet | `tmutil` |

**No machine id, no removal.** A container has no `/etc/machine-id` unless it is given one,
and then nothing may be removed on a scan's word: sparekit can't tell which computer the
scan is of. The tests need a machine id to run.

## Places

`{app}`, `{caches}` and `{data}` are where `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and
`XDG_DATA_HOME` say, when that is a whole path; else `~/.config`, `~/.cache` and
`~/.local/share`.

| What | On Linux |
|---|---|
| The trash | `$XDG_DATA_HOME/Trash/files`, else `~/.local/share/Trash/files`: [below](#the-trash) |
| Package tools' caches | npm `~/.npm`, pip `~/.cache/pip`, uv `~/.cache/uv`, Yarn `~/.cache/yarn` (its Linux name), pnpm `~/.local/share/pnpm/store`; Go, Gradle and Cargo under the home folder as on macOS (*check* each against the tool's own "where is your cache") |
| Homebrew's cache | `~/.cache/Homebrew`, where Homebrew is installed |
| Android SDK | `~/Android/Sdk`; emulators in `~/.android/avd` |
| Virtual machines (shown only) | libvirt's `~/.local/share/libvirt/images`; as on macOS, Colima's `~/.colima`, Lima's `~/.lima` and Podman's machines under `~/.local/share/containers`. Docker's own folder is root's: to be shown only when it can be read |
| `rustup` | the user's own, `/usr/bin/rustup`, `/usr/local/bin/rustup` |
| AI models | Ollama, Hugging Face and the rest in the same folders under the home folder (*check*) |
| Where people keep their work | `~/Developer`, `~/Projects`, `~/projects`, `~/code`, `~/src` |
| Xcode, simulators, iPhone backups, CocoaPods | none |

**Holders' records.** Claude Code's are in `~/.claude` and Codex's in `~/.codex`, as on
macOS; Cursor and other desktop programs keep theirs under `~/.config` (*check* each). The
Claude app has no Linux version, so its holder reads nothing here: absent, not unread.

## The trash

The desktop's trash follows the freedesktop rule: a thing moved into `Trash/files` gets a
note in `Trash/info/<name>.trashinfo` (its path, every byte but letters, digits and `/-_.~`
written as `%XX`, and when), so the file manager can put it back too. The note goes when
`restore` moves the thing back. Tried in the tests; not yet in a file manager.

- **A resource on another disk than the trash is kept.** The check of whether the action
  can be done here finds a holding of type review on it (`other_disk`). The volume's own
  `<top>/.Trash-<uid>` isn't used yet.
- **A machine with no trash folder** (a server, or a new desktop before anything was thrown
  away) uses sparekit's own trash:
  [systems.md](systems.md#a-machine-with-no-trash). Nothing is written beside it.

## Asking a person

Asked for by the owner on 2026-12-19. Where an agent's client can't ask (no elicitation),
and for the page outside a terminal, Linux shows a dialog of `zenity`:

- **Only `/usr/bin/zenity`, never by name**, and only when it is a file of root's that nobody
  else can write: a program of that name earlier in `PATH` would answer for the person.
- **Only with a screen** (`WAYLAND_DISPLAY`, or `DISPLAY` when X11 is allowed), and never over
  SSH. With none, it refuses: a person answers in a terminal, or a policy does.
- **The button that removes is not the default** (`--default-cancel`). Return and Escape
  answer no, and so do ten minutes with no answer (`--timeout=600`), a dialog that couldn't
  be shown, and any option a version of zenity doesn't know: only options every version has
  are passed.
- **The words go in as one argument each** and are shown as written (`--no-markup`). They
  are read as UTF-8 whatever locale sparekit was started with (`LC_ALL=C.UTF-8` when it
  isn't UTF-8): otherwise zenity refuses any word that isn't ASCII.

**X11 and Wayland.** On X11 any program of the same user can press a button in another
program's window, so an agent that set out to answer for the person could, as one that
fakes a terminal can. On Wayland it can't. The owner chose on 2026-12-19 to ask on X11 all
the same, with a way to turn it off: `"dialog_on_x11": false` in the settings shows the
dialog under Wayland only, and then zenity is started with `GDK_BACKEND=wayland` whatever
the environment says. With it off and only an X11 screen, nothing is asked and nothing goes.

KDE's `kdialog` isn't used ([why](#what-macos-has-and-linux-doesnt-yet)). On KDE with no
`zenity`, an agent's removal refuses and the person answers in a terminal.

## The machine no one sits at

A Linux server or a small board is the case `run-policy` was built for
([policy.md](policy.md)). There:

- no dialog and no page: the command line and the policy only;
- no trash: what a policy removes waits in sparekit's own trash for `hold_days`, and is then
  deleted. Only what is on that folder's disk can go there: a repo on another disk is kept
  (`other_disk`, a holding of type review);
- a slow disk: a first scan may take minutes. Measure before changing anything.

## What was tried

**In a Debian 12 arm64 container** (Rust's official image), as a plain user: the core, the
CLI and the MCP server compile and the whole suite passes; the tests that use APFS clones
are macOS's only. A scan of two made-up repos and a pip cache gave, to the byte, what
`du --block-size=1` says, and kept the repo a process stood in.

**On a real machine** (a Raspberry Pi 5 file server, Debian 12 arm64, ext4, as root):

- A scan read all 267 processes `ps` lists, every user's, and the memory and swap numbers
  `free` gives, in a tenth of a second.
- Made-up repos and a pip cache in a folder of their own: the sizes are `du`'s to the byte,
  and the repo a process stood in was kept.
- By a policy, of three old repos the build folder of the one nobody stood in went to
  sparekit's own trash, readable by its owner only; the one a process stood in stayed, and
  so did the one a Docker container stood in through a mount. Git saw the repo as before;
  `restore` put the folder back to the byte. Removed again and made to look 31 days old, it
  was deleted by the next policy run, logged, and the disk got its 30 MB back.

**On a desktop** (Ubuntu 26.04, GNOME on Wayland), at a terminal: a worktree was removed (its
branch and commit stayed, and it can be restored); a process working in a repo kept that
repo's build folder; a dev server left behind by a closed terminal was kept while younger
than the rule and stopped once older: it ended, its port was free, and the build folder it
had kept was offered. A new Ubuntu has no trash folder until something is thrown away, so
sparekit kept what it removed in its own trash.

## What macOS has and Linux doesn't yet

From the command line and through an agent, Linux is as macOS. What is missing:

1. **The app, beyond a `.deb`.** The same code as on macOS: a window on the page, a tray
   icon, scans on a timer, packed as `sparekit-app_*.deb`. Tried on the Ubuntu desktop above,
   installed with `apt`: the window and the tray icon show, the button opens the dialog, a
   build folder was removed and a rule changed, each after its dialog. Once, after the
   system updated itself and before it was restarted, the window was black until
   `WEBKIT_DISABLE_DMABUF_RENDERER=1` was set; after the restart it wasn't needed. No
   AppImage yet.
2. **Asking under KDE.** KDE's `kdialog` was tried (22.12, on a made-up screen) and can't be
   used: in each of its forms (`--yesno`, `--warningyesno`, `--warningcontinuecancel`,
   `--warningyesnocancel`) Return presses the button that does it, and no option changes
   that. Turning the buttons round doesn't help: a `kdialog` that fails to start also ends
   with 1, the code of its other button.
3. **Not seen yet on a real machine**: the desktop's trash in its file manager; where Claude
   Code, Codex and Cursor keep their data on Linux; tools' versions and AI models.
4. **A package manager's own list.** `install.sh` in the repo, and the programs and a `.deb`
   on each release; no apt repository, Homebrew formula or update by itself yet.

## Getting it

A version tag builds one statically linked file (musl) for each of x86_64 and arm64, a
`.deb` of the CLI and the MCP server, and the app's `.deb`, and attaches them to the release
(`.github/workflows/release.yml`). The arm64 file built in a container ran on the real
machine, the MCP server too. *check* 32-bit ARM, if a board runs it: file sizes and times
are 64-bit in the code, the system's own types are not.

## Checks

- **Every change**: compile and the whole suite in a Linux container on the developer's Mac.
  CI does the same on every push ([systems.md](systems.md#checks)).
- **What a container can't show**: other users' processes, a real disk, systemd, a
  desktop's trash, on a real machine.
- **Before a version, by hand**: [checks/linux](../checks/linux/README.md) installs a
  release's packages on a screen in a container and presses keys as a person would. It
  checks the dialog (Return and Escape keep, only the button removes; no screen, or
  `"dialog_on_x11": false` on X11, asks nothing and removes nothing), the app, and that
  `kdialog` still can't be used. If that last check fails, `kdialog` has changed and the
  choice is to be made again.
