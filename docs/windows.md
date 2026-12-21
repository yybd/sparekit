# Windows

*English · [עברית](he/windows.md)*

What is the same on every system, and the order a system is opened in, are in
[systems.md](systems.md). This page is how Windows is to answer; *seen* was looked at on a
Windows 11 ARM64 virtual machine.

**Built (stages 9.1 and 9.2):** `platform/windows.rs` answers every question below through
Windows's own calls (`windows-sys`); a path's one form is `platform/winpath.rs`, and who
works inside a folder is read as [below](#who-works-inside-a-folder). `can_change` closes the
system and only `scan` ships ([systems.md](systems.md#opening-a-system-step-by-step)) until
a scan is checked by hand on a real machine; every method but `none` is review. The file's
own comment says what each answer reads and what stays unknown.

## Who works inside a folder

This answer decides safety. Two checks rest on it ([model.md](model.md#4-check)): "a file
open in it", which applies to every resource, and "a process runs from it", which the kinds
choose. It matters more than on macOS: Windows refuses to
delete a file that is open, so a `git worktree remove` on a folder in use can stop halfway,
with part of it deleted.

Windows has no command like `lsof` and no documented call for another process's working
folder.

| Option | Good | Bad |
|---|---|---|
| Read it from each process's memory (`NtQueryInformationProcess`, then `ReadProcessMemory`) | the same answer as `lsof`, with the process's name | undocumented layout; can't read elevated processes |
| Ask Windows for the folder: open or rename it in a way that fails while anyone has anything inside it | catches every process, elevated ones too, and open files as well | says *that* something is there, not what; a probe by rename touches the user's folder |
| Restart Manager (`RmGetList`) | documented; names the processes | works on files, not folders or working folders |

Proposed: the first for the scan, since it names the process; the second when the core
asks every check again right before removal. A process that can't be read is reported as
not read. When the way used at that moment can't run, the check couldn't look, whether or
not the other can: every resource with a place on the disk has an unknown holding, and
nothing is removed. A scan-only test covers each way failing alone.

**Built (stage 9.2): the first.** Each process of the user's is read three ways: its working
folder from its own memory (its PEB's `CurrentDirectory`, the 32-bit copy for a WOW64
process), the files its handles name (the system's list of handles, `NtQuerySystemInformation`;
each file handle is copied and asked its path, only when it is a file on a disk, since asking
a pipe can hang), and its program and the modules it loaded (a native addon in
`node_modules` has no handle open). Whose a process is comes from its SID
(`WTSEnumerateProcessesEx`), so an elevated process of the user's is the user's. The rules
are Linux's, in `platform/winopen.rs`, whose tests run on every system: another user's
process is left alone; one whose user isn't told, in the user's session, counts as the
user's; one of the user's, still running, that couldn't be read whole (an elevated one, when
sparekit isn't) leaves every folder unknown; one that ended a moment after holds nothing.
**Except a process Windows protects** (the owner's word, 21.12.2026): a protected process
(PPL), which only a program signed by Microsoft or an antivirus maker can be, can't be read
by anyone, administrators included; Defender's `DefenderSessionHelper.exe` runs as the user
on every machine (*seen* on GitHub's runner), and every folder would be unknown. Read in
part, it leaves the folders alone, as the system's own programs do on Linux, and what of it
can be read still is. Whether it is protected is asked of Windows
(`ProcessProtectionInformation`), never told by a name.
The process list, the handle list, a working folder and a process's handles each failing
alone are tested. The reading is given up on after a minute. Not read: a file a process
mapped and then closed. The second way, asking Windows about the folder right before a
removal, waits for 9.3, when there are removals.

## Stopping a process

There is no way to ask a program without a window to end: the only call ends it at once,
which sparekit never does (a process is asked to end, never killed). Proposed, for the
owner: the platform has no way to carry out a stop on Windows (`ask_to_end` has no answer).
The check of whether the action can be done here then finds a holding of type review on
every resource of the `proc-*` kinds: they are listed and not offered there.

## The answers

| Question | On Windows |
|---|---|
| `meta` | `GetFileInformationByHandle`: volume serial number, file index, number of links; allocated bytes from `GetCompressedFileSizeW`, or `FileStandardInfo.AllocationSize` from an open handle. Slower: one open per file. `owner` and `others_write` become one question, "is this the administrators' file, that no one else may write", answered from the owner and the access list |
| `list_in_full` | none at first. `FindFirstFileExW` with `FindExInfoBasic` gives names, sizes and times in one pass, but the file index and links still need a handle each |
| `private_bytes` | NTFS shares no blocks between files: the allocated bytes. ReFS (Dev Drive) clones do share (*check*) |
| `disk_bytes` | `GetDiskFreeSpaceExW` |
| `processes` | the list from `CreateToolhelp32Snapshot`; full command lines from WMI `Win32_Process.CommandLine` or the memory read above |
| `open_files` | [above](#who-works-inside-a-folder) |
| `sockets` | `GetExtendedTcpTable` |
| `services` | a process the service manager started: `EnumServicesStatusExW` gives their pids |
| `pid_alive` | `OpenProcess` and `GetExitCodeProcess`; "access denied" means alive |
| `ask_to_end` | none: [above](#stopping-a-process) |
| `memory(pid)` | `GetProcessMemoryInfo`: what it takes in RAM (the working set), and its private bytes less that |
| `memory_now` | `GlobalMemoryStatusEx` and `GetPerformanceInfo` |
| `uid`, `ADMIN` | the user's SID, and the Administrators group's |
| `computer` | `MachineGuid` in the registry |
| `os_version` | `RtlGetVersion` |
| `symlink` | `symlink_file` / `symlink_dir`, which need Developer Mode or admin rights. Developer Mode is off by default (*seen*); then a link in a worktree can't be copied out, and the worktree is kept |
| `private`, `only_mine` | nothing to do when the state folder is under `%LOCALAPPDATA%`, which only the user reads (*check*) |
| `path_of` | a `file:///C:/…` address, as UTF-8 |
| `one_form`, `inside` | [Paths](#paths) |
| `state_dir` | `%LOCALAPPDATA%\sparekit` |
| `temp` | the user's temp folder (*check*) |
| `alert`, `has_alert` | `TaskDialogIndirect`, with Cancel as the default button and closing it meaning no. Until it exists, a removal the client can't ask about refuses, which is right |
| `show`, `open` | `explorer`; `ShellExecuteW` |
| `copy` | to decide |
| `plist`, `local_snapshots` | none |

**Beyond the platform's answers**, code that runs everywhere needs on Windows:

- **Reparse points are never walked into**: symbolic links as today, and junctions too
  (pnpm uses them in `node_modules`), and OneDrive's placeholders. *check* what Rust's
  `is_symlink` says about a junction.
- **Each child process gets `CREATE_NO_WINDOW`**, or the app flashes a console window on
  every `git` call. `LC_ALL=C git …` works with Git for Windows.
- **Replacing `last-scan.json` by `rename`** fails while another process has it open: retry.
  The lock (`File::try_lock`) works as is.
- **Expanding `~`** in the MCP server: `USERPROFILE`, and `~\` as well as `~/`.

## Paths

- **One form before any comparison.** `canonicalize` gives `\\?\C:\…`, git prints `C:/…`, and
  case doesn't count. `one_form` and `inside` bring every path to one form. **A missed match
  means a folder in use looks free**, so they get their own tests on Windows.
- **The 260-character limit**: `node_modules` passes it. `\\?\` paths from the start, and
  `core.longpaths` for git. Long paths are off on the test machine (`LongPathsEnabled` is 0,
  *seen*).
- **The home folder** is `USERPROFILE`. Without it, `home()` must be an error, not `/`.
- **A path is searched by its folders, never as text**: `.claude/worktrees` is two
  components, not a string with slashes.

## Places

| What | On Windows |
|---|---|
| The trash | the Recycle Bin: [below](#the-recycle-bin) |
| Package tools' caches | npm `%LOCALAPPDATA%\npm-cache`, pip `%LOCALAPPDATA%\pip\Cache`, uv `%LOCALAPPDATA%\uv\cache`, Yarn `%LOCALAPPDATA%\Yarn\Cache`, pnpm `%LOCALAPPDATA%\pnpm\store`; Go, Gradle and Cargo under `%USERPROFILE%`; NuGet `%USERPROFILE%\.nuget\packages`, new here (*check* each) |
| Android SDK | `%LOCALAPPDATA%\Android\Sdk`; emulators in `%USERPROFILE%\.android\avd` |
| Virtual machines (shown only) | WSL 2 disks, `ext4.vhdx`, one per distribution; Docker Desktop's and Podman's among them |
| Where people keep their work | as on macOS, and `%USERPROFILE%\source\repos`, Visual Studio's default |
| Homebrew, CocoaPods, Xcode, simulators | none |

**Holders' records.** Claude Code's are in `%USERPROFILE%\.claude` (*seen*); Codex's and
Cursor's under `%USERPROFILE%` as on macOS (*check*). The Claude app keeps its data in
`%APPDATA%\Claude` (*check*: a Store-style install keeps it under
`%LOCALAPPDATA%\Packages\…`).

## The Recycle Bin

On Windows the platform carries out moving to the Trash with the Recycle Bin
([model.md](model.md#7-core)). Proposed first: through `IFileOperation` with
`FOFX_RECYCLEONDELETE`, which must be told to fail, or it deletes for good what is too big
for the bin, or everything when the bin is off.

**Built (stage 9.3): a rename, as on the other systems.** Each user's bin is a folder,
`C:\$Recycle.Bin\<SID>`. A thing is renamed into it under a name as Windows gives it (`$R`
and six letters or digits, with its extension), and the note Explorer reads is written
beside it (`$I`, version 2: where it was, in its one form, and when it went), so Explorer
lists it and can put it back. It comes back by the same rename, and the note goes. The log
keeps the `$R` path: that is the thing's identity in the bin. A rename never deletes for
good, whether the bin is full or off; a thing on another drive fails, and nothing moves.
Windows makes the folder at the first thing put in the bin; until then there is none, and
what sparekit removes waits in its own folder (it doesn't make the bin: Windows gives it its
own permissions). A folder's size in the note is 0, which only the bin's size column shows.
The names and the note are worked in `platform/winbin.rs`, whose tests run on every system.

The fifteen cases run on Windows, on the Linux and the Windows layouts of the made-up
machine (`tests/fixture`); the Windows layout answers as the Linux one on every system. A
case that stops a process (9.6), removes a worktree (9.5), or builds its scene with a Unix
mode or `/proc` stays Unix only and says so; so do `tests/safety.rs`, `tests/interfaces.rs`
and `tests/holders_out.rs` for now. *Not yet:* a build folder gone to the bin and back on a
real machine, by hand.

## The app

| On macOS | On Windows |
|---|---|
| A menu bar item with the total as its title | the notification area shows an icon only: the total goes in its tooltip and menu |
| An app bundle with the servers inside | Tauri's installer (NSIS) with the two `.exe` files. Agents keep `sparekit-mcp.exe` running, and a running `.exe` can't be replaced, so an update has to deal with that |
| Developer ID and notarization | a code-signing certificate, or SmartScreen warns |
| Texts that say Trash, Finder, Xcode | words by system ([systems.md](systems.md#the-shared-steps), S5) |

## Seen on the test machine

- No C++ build tools: Rust's Windows target needs Visual Studio's Build Tools to link.
  Checking and building the tests works from a Mac with the target added and `cargo-xwin`
  (the bundled SQLite needs a Windows C compiler); running them doesn't: they run on
  GitHub's Windows runner.
- `winget` is there; `sqlite3` and Git are not.
- On GitHub's Windows runner (*seen*): git checks files out with CRLF line endings unless
  told not to (`.gitattributes` keeps this repo's in LF); `git worktree add` refuses a
  `\\?\C:\…` path ("could not create leading directories"), so a path given to git is
  given in its one form; and pid 1 is no process.

## Order

1. Paths to one form: `one_form` and `inside`, with tests on Windows.
2. Who works inside a folder, with tests. Until it passes, only `scan` ships.
3. The rest of the answers above.
4. The Recycle Bin, moving to it and bringing back.
5. Kinds that come back by themselves: build folders, then caches.
6. Android and WSL disks, then agents' worktrees, last of the kinds.
7. Stopping processes, once there is a way to ask one to end. Until then the platform says
   it can't, and a stop is refused: in the shared cases that refusal is the right answer.
8. The app's installer and its notification-area icon.

This follows the order every system opens in ([systems.md](systems.md)). The tests where
one way of finding who works in a folder fails and the other runs are planned with step 2.

**WSL is a system of its own.** Agents that run inside it keep their worktrees on its Linux
disk, where the Linux build runs ([linux.md](linux.md)).

## Checks

The suite builds its cases with `sleep`, `touch`, `/bin/sh` and Unix file modes. Each needs
a Windows form, and the suite runs on GitHub's Windows runners, which cost nothing on this
public repo ([systems.md](systems.md#checks)).
