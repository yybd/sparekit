# What Windows needs

The plan and its order, and the steps shared with Linux, are in [systems.md](systems.md).
This is Windows's table. **Nothing here was built**; rows marked *check* are assumptions to
verify on a Windows machine first, and *seen* was looked at on a Windows 11 ARM64 virtual
machine.

The git logic, the classification rules, the page, the MCP protocol, the scan file and the
log carry over. What doesn't is everything that asks the operating system something.

## The one that decides safety: who works inside a folder

On macOS, `lsof -d cwd` lists every process's working directory, and when it can't run,
nothing is removable. Windows has no such command and no documented API for another
process's working directory.

| Option | Good | Bad |
|---|---|---|
| Read it from each process's memory (`NtQueryInformationProcess`, then `ReadProcessMemory`) | the same answer as `lsof`, with the process's name | undocumented layout; can't read elevated processes |
| Ask Windows for the folder: open or rename it in a way that fails while anyone holds anything inside | catches every holder, elevated ones too, and open files as well | says *that* it is held, not by whom; a probe by rename touches the user's folder |
| Restart Manager (`RmGetList`) | documented; names the processes | works on files, not folders or working directories |

Proposal: the first for the scan (it names the process), the second as the recheck right
before removal. A process that can't be read must be reported, and the rule stays: if
the check can't run, nothing is removable.

It matters more than on macOS: Windows refuses to delete a file that is open, so a
`git worktree remove` on a folder in use can stop halfway, with part of it deleted.

## System calls and commands in the core

| Today | Where | On Windows |
|---|---|---|
| `MetadataExt::blocks()` × 512, allocated size | `size.rs` | `GetCompressedFileSizeW`, or `FileStandardInfo.AllocationSize` from an open handle. Slower: one open per file |
| `dev()`, `ino()`, `nlink()`: one volume, hard links once | `size.rs` | `GetFileInformationByHandle`: volume serial number, file index, number of links |
| Symbolic links not followed | `size.rs`, `saved.rs`, `discover.rs` | the same, and **junctions** too: pnpm uses them in `node_modules`. Anything with a reparse point is never walked into (*check* what Rust's `is_symlink` says about junctions; OneDrive placeholders are reparse points as well) |
| `std::os::unix::fs::symlink`, copying a link | `saved.rs` | `symlink_file` / `symlink_dir`, which need Developer Mode or admin rights. If a link can't be copied, the worktree is kept, by the existing rule |
| `statfs`, free space | `util.rs` | `GetDiskFreeSpaceExW` |
| `kill(pid, 0)`, is it alive | `util.rs` | `OpenProcess` and `GetExitCodeProcess`; "access denied" means alive |
| `ps -axww`, full command lines (running emulators) | `util.rs` | WMI `Win32_Process.CommandLine`, or the same memory read as above |
| `lsof` | `hosts.rs` | see above |
| `sqlite3`, Codex's threads | `hosts.rs` | not part of Windows: link SQLite (`rusqlite`, bundled) there |
| `plutil`, DerivedData's project | `caches.rs` | not needed: no Xcode |
| `xcrun simctl` | `items.rs`, `config.rs` | not needed: already off outside macOS. The page should say "not on this system", not "couldn't read" |
| Moving into `~/.Trash` with `rename` | `items.rs`, `restore.rs` | the Recycle Bin, through `IFileOperation` with `FOFX_RECYCLEONDELETE`. It **deletes for good** what is too big for the bin, or when the bin is off, unless told to fail: it must be told to fail. Putting back needs the item's identity in the bin, so the log has to keep that and not a path |
| `File::try_lock`, the lock | `state.rs` | works as is |
| `rename` over `last-scan.json` | `state.rs` | works, but fails while another process has the file open: retry |
| `LC_ALL=C git …` | `git.rs` | works with Git for Windows. Each child process needs `CREATE_NO_WINDOW`, or the app flashes a console window on every call |

## Paths

| Today | On Windows |
|---|---|
| `HOME` | `USERPROFILE`. Without it `home()` is `/`: that must become an error, not a default |
| State in `~/Library/Application Support/sparekit` | `%LOCALAPPDATA%\sparekit` |
| Claude desktop, `~/Library/Application Support/Claude` | `%APPDATA%\Claude` (*check*: a Store-style install keeps it under `%LOCALAPPDATA%\Packages\…`) |
| `~/.claude/sessions`, `~/.codex`, `~/.cursor/worktrees` | the same under `%USERPROFILE%` (*check*) |
| Android SDK, `~/Library/Android/sdk` | `%LOCALAPPDATA%\Android\Sdk`; emulators in `%USERPROFILE%\.android\avd` as today |
| `~/Library/Caches/…` per package tool | npm `%LOCALAPPDATA%\npm-cache`, pip `%LOCALAPPDATA%\pip\Cache`, uv `%LOCALAPPDATA%\uv\cache`, Yarn `%LOCALAPPDATA%\Yarn\Cache`, pnpm `%LOCALAPPDATA%\pnpm\store`; Go, Gradle and Cargo under `%USERPROFILE%`; NuGet (`%USERPROFILE%\.nuget\packages`) is new; Homebrew and CocoaPods go (*check* each) |
| VMs: Colima, Lima, Docker, OrbStack, Podman | WSL 2 disks (`ext4.vhdx`, one per distribution), Docker Desktop's and Podman's among them. Shown only, as today |
| Default folders `~/Developer`, `~/Projects`, `~/code`, `~/src` | add `%USERPROFILE%\source\repos`, Visual Studio's default |
| `"/.claude/worktrees/"` searched as text | `discover.rs`: compare path components, not text |
| Comparing paths with `starts_with` | `canonicalize` gives `\\?\C:\…`, git prints `C:/…`, and case doesn't matter. Every path has to be brought to one form before it is compared. **A missed match here means a worktree in use looks free**, so it needs its own tests |
| The 260-character limit | `node_modules` passes it. Use `\\?\` paths, and `core.longpaths` for git |

## The surfaces

| Today | Where | On Windows |
|---|---|---|
| `osascript` dialog, when the client can't ask | `sparekit-mcp` | `TaskDialogIndirect`, with Cancel as the default button and closing it meaning no. Today it refuses there, which is right until this exists |
| `open <url>` | `sparekit` | `ShellExecuteW` |
| Expanding `~/` | `sparekit-mcp` | `USERPROFILE`, and `~\` |
| Menu bar item with a total as its title | the app | the notification area shows an icon only: the total goes in the tooltip and the menu |
| App bundle with the servers inside | the app | Tauri's installer (NSIS) with the two `.exe` files. Agents keep `sparekit-mcp.exe` running, and a running `.exe` can't be replaced, so an update has to deal with that |
| Developer ID and notarization | the app | a code-signing certificate, or SmartScreen warns |
| Texts that say Trash, Finder, Xcode | `page.html`, `items.rs` | wording by system, from a field in the scan |

## Tests

The tests use `sleep`, `touch`, `/bin/sh` and Unix file modes to build their cases. Each
needs a Windows form, and the suite has to run on a Windows machine: on this public repo,
GitHub's Windows runners are free.

## What the compiler lists

`cargo check -p sparekit-core --target aarch64-pc-windows-msvc` fails on these, and only
these: the answers `platform` has for macOS and not for Windows.

| Answer | On Windows |
|---|---|
| `meta` | `GetFileInformationByHandle`: volume serial number, file index, number of links; allocated bytes from `GetCompressedFileSizeW`. `owner` and `others_write` become one question, "is this the administrators' file, that no one else may write", answered from the owner and the access list |
| `list_in_full` | `FindFirstFileExW` with `FindExInfoBasic` gives names, sizes and times in one pass; file index and links still need a handle each, so: none at first |
| `private_bytes` | none: NTFS shares no blocks between files. ReFS (Dev Drive) clones do (*check*) |
| `disk_bytes` | `GetDiskFreeSpaceExW` |
| `processes`, `open_files` | see "who works inside a folder" above; the list itself from `CreateToolhelp32Snapshot` |
| `sockets` | `GetExtendedTcpTable` |
| `services` | a process the service manager started: `EnumServicesStatusExW` gives their pids |
| `pid_alive` | `OpenProcess` and `GetExitCodeProcess`; "access denied" means alive |
| `ask_to_end` | none: see the decision in [systems.md](systems.md) |
| `memory(pid)` | `GetProcessMemoryInfo`: working set, and private bytes less it |
| `memory_now` | `GlobalMemoryStatusEx` and `GetPerformanceInfo` |
| `uid`, `ADMIN` | the user's SID, and the Administrators group's |
| `computer` | `MachineGuid` in the registry |
| `os_version` | `RtlGetVersion` |
| `symlink` | `symlink_file` / `symlink_dir`; Developer Mode is off by default (*seen*), and then it fails: the worktree is kept |
| `private`, `only_mine` | nothing to do when the state folder is under `%LOCALAPPDATA%`, which only the user reads (*check*) |
| `path_of` | a `file:///C:/…` address, as UTF-8 |
| `state_dir` | `%LOCALAPPDATA%\sparekit` |
| `sqlite_rows` | not part of Windows (*seen*): S4 |
| `plist`, `local_snapshots` | not asked |
| `alert`, `show` | `TaskDialogIndirect`; `explorer` |

## Seen on the test machine

- Long paths are off (`LongPathsEnabled` is 0): `\\?\` paths are needed from the start.
- No C++ build tools: Rust's Windows target needs Visual Studio's Build Tools to link.
  Checking that the code compiles works from a Mac, with the target added; running the
  tests doesn't.
- `winget` is there; `sqlite3` and Git are not.
- Claude Code's folder is `%USERPROFILE%\.claude`, as on macOS.

## Order

Step 1 of the first version of this page, one `platform` module, is done. The rest:

1. The shared steps S1 to S3 in [systems.md](systems.md): done on macOS.
2. Paths to one form: `one_form` and `inside` for Windows, with tests on Windows.
3. Who works inside a folder, with tests. **Until it passes, `remove` refuses on Windows**
   and only `scan` ships.
4. The answers in the table above.
5. Agent worktrees first, then build folders and the Recycle Bin, then Android, caches and
   WSL disks.
6. The app's installer and its notification-area icon.

WSL is a separate question: agents that run inside it keep their worktrees in the Linux
disk, where the Linux build of the core runs ([linux.md](linux.md)).
