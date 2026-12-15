# Design

## Shape

One tool, built from modules. Each module knows one kind of item: how to find it, how to
classify it, how to explain it, and how to remove it safely. A shared core keeps the
deletion log, the last scan and a lock, and every surface sits on top of that core.

```
 sparekit (CLI, --json)    sparekit-mcp (MCP, stdio)    [later: desktop app]
            \                       |                       /
             +----------- sparekit-core (Rust) -----------+
                       modules · scan · log · lock
```

**The desktop app (planned).** One app runs everything: the engine, the scheduled scans
and the MCP server that agents connect to. Its window *is* the live page (`page.html`),
the same file `sparekit serve` shows, in a native window instead of a browser tab, so
there is one interface to keep. Removal and restore stay where they are today, in the
core, behind the same confirmation rules; the page gains buttons only through the core's
`remove`/`restore` with the user confirming in the app itself. Not started.

State lives in `~/Library/Application Support/sparekit/`: `last-scan.json`, `log.jsonl`,
`lock`, and `saved/<id>-<time>/`, the copied-out ignored files of removed worktrees.

## Modules, in order

1. **Agent worktrees** (v0): `<repo>/.claude/worktrees/*`, `~/.cursor/worktrees`,
   `~/.codex/worktrees`, and any worktree that `git worktree list` reports under a scan root.
2. **Simulators, emulators and VMs**: iOS simulators and runtimes, Android emulators and
   system images, and VM disks (Colima, Lima, Docker Desktop, OrbStack, Podman). These are
   the largest items that general cleaners only flag. See below.
3. **Build output and caches**: Xcode's DerivedData and device support files, the build
   folders of repos nobody has worked on for a while, and package caches (shown with the
   tool's own command, never removed). See below.

## Classifying a worktree

| Field | How |
|---|---|
| size | Allocated blocks. The report says that hard-linked and cloned blocks are counted more than once. |
| branch | `git worktree list --porcelain` |
| merged | `git rev-list --count <default>..HEAD` is 0. Squash merges are caught with `git cherry`. |
| dirty | `git status --porcelain` is not empty |
| in use | A process's working directory is inside the worktree (`lsof -d cwd`), plus running Claude Code processes from `~/.claude/sessions/<pid>.json` (which name the session). If processes can't be listed, nothing is removable. |
| held by a session | See "Sessions that hold a worktree" below. |
| locked | `git worktree list` says `locked` |

## Principle: nothing hidden

The motto, and it comes before every other rule: the user sees what sparekit searched, what
it would delete, and what that costs, before anything is deleted.

- Every scan lists its **sources**: the folders walked, the agent folders, the host records
  read (and whether they could be read), the process check, and the recency rule.
- Every worktree carries its **parts**: allocated bytes per build folder (`node_modules`,
  `target`, `.venv`, `Pods`…) and "other files", each with how it comes back.
- **Ignored files that aren't build output** (`.env`, local settings) are listed by name.
  `git worktree remove` deletes them without `--force`, and no build brings them back, so
  sparekit copies them into `saved/` first; if the copy fails, nothing is removed. Over
  100 MB of them (generated releases, vendored frameworks), no copy is made and the
  worktree is kept. On the test Mac 22 of 27 agent worktrees had such files, most of them
  a few kilobytes (`.claude/settings.local.json`, generated schemas): blocking them all
  would have made the module useless, deleting them silently would have broken the motto.
- **One summary of the cost** (deletes / keeps / loses) is shown by `explain`, by the CLI's
  question, by the MCP confirmation and on the page.
- The **live page** (`sparekit serve`, and started by the MCP server's first scan) shows the
  latest scan and rescans every 5 minutes. It is read-only, listens on 127.0.0.1 only,
  answers only `Host: 127.0.0.1` or `localhost` (no DNS rebinding), and a rescan needs a
  custom header that no other web page can send.
- The page builds every sentence from the scan's data (`scope`, `held.session`,
  `in_use[].kind`, `lease`, `parts`), so a language is one dictionary in `page.html`.
  English and Hebrew today; Hebrew turns the page right-to-left, and paths and branch
  names stay left-to-right inside it.

## Safety rules — every module keeps them

1. **Remove only ids from the last scan.** An agent can't pass a path.
2. **Recheck right before removing.** The item must still be clean, still not in use, and
   unchanged since the scan.
3. **Use the owner's own tool to remove.** `git worktree remove` without `--force`, so git
   refuses anything it would lose. For other modules: Trash, or the vendor's command
   (`xcrun simctl`).
4. **Skip what is in use, dirty or locked.** Report it and say why.
5. **One removal at a time** across the CLI, the MCP and the app. That's what the lock is for.
6. **Log everything, and report freed space as measured** (free space before and after),
   not as the sum of `du`. The log is also what `restore` reads.
7. **The user confirms, not the agent.** The CLI asks y/N on a terminal and refuses without
   one unless given `--yes`. The MCP server asks through elicitation when the client
   supports it, and otherwise through a macOS system dialog. It has no argument an agent
   could set to confirm on the user's behalf.
8. **What no tool brings back is copied out first, or not removed.** Git-ignored files that
   aren't build output are copied before `git worktree remove`; too large to copy means kept.

## Sessions that hold a worktree

A session can hold a worktree with no process inside it: a Claude desktop session that is
open but idle has no running process, and removing its worktree breaks it.

- **Claude desktop app:** it keeps a registry of the worktrees it made,
  `~/Library/Application Support/Claude/git-worktrees.json`, where each entry has
  `leasedBy: local_<session id>`. The session's own file,
  `claude-code-sessions/*/*/local_<id>.json`, says `isArchived`. A worktree leased by a
  session that isn't archived is **held, however old it is**. A worktree whose session is
  archived is judged on the other rules. On the test Mac, 17 of 23 leased worktrees had
  not been touched for more than 7 days: a recency rule alone would have offered them
  for removal.
- This is the app's private data, not a published API. sparekit reads it only at schema
  version 2. Another version, or a file it can't parse, is reported in the scan, and its
  worktrees fall back to the recency rule.
- **Codex:** its data folder holds `state_<n>.sqlite`, whose `threads` table gives each
  thread's `cwd`, `title`, `updated_at` and `archived`. A thread that isn't archived and
  works inside a worktree **holds** it, however old. sparekit reads the newest
  `state_<n>.sqlite` with the system's `sqlite3`, read-only; when that open fails it reads
  the file as it stands (`immutable=1`), which can miss the last writes still in the
  write-ahead log. So the record only ever adds holds: a thread it can't see, or a file it
  can't read (reported in the scan), leaves the worktree to the recency rule. Private data
  like the desktop registry: read only while the columns above exist.
- **Everything else** (Claude Code CLI worktrees, Cursor): no host record was found.
  A worktree touched in the last N days (default 7, `--recent-days`) counts as held, and
  the scan says why. "Touched" is the newest of the worktree folder, its index, its HEAD
  and its HEAD reflog.

## Simulators, emulators and VMs

Each is an `item` in the scan: a kind, a key, a size, the last time it was used, and its
reasons, costs and how it comes back as structured facts (`code` and values), so the CLI
words them in English and the page in any language.

| Kind | Found from | Kept while | Removed with | Loses |
|---|---|---|---|---|
| iOS simulator | `xcrun simctl list devices -j` | running, or used in the last N days | `xcrun simctl delete <udid>` | its apps (named) and their data |
| Simulator runtime | `xcrun simctl runtime list -j` | a simulator on it runs or has apps; used in the last N days; simctl says not deletable | `xcrun simctl runtime delete <id>` | nothing of yours: a download. Empty simulators on it stop working until it is back |
| Android emulator | `~/.android/avd/*.ini` and `*.avd` | running (its `-avd` command line, or the pid in its lock file); used in the last N days | moved to the Trash with its `.ini` | its apps, their data, snapshots |
| Android system image | `<sdk>/system-images/*/*/*` with a package file | an emulator boots from it | moved to the Trash | nothing of yours: a download |
| VM | the tool's disk folder | always: shown only | never | every image, container and volume |

- **Simulator sizes** are what simctl reports (`dataPathSize`); walking 100 GB of simulators
  on every scan would make the page's rescans too slow. Everything else is allocated blocks.
- **"Used"** is simctl's `lastBootedAt` or the newest of the simulator's `device.plist` and
  data folder; for a runtime its `lastUsedAt`; for an emulator the newest file in its folder.
- **Android goes to the Trash** because `sdkmanager` and `avdmanager` are often not
  installed (Android Studio doesn't install the command-line tools by default), and the
  Trash can be undone. The space comes back when the Trash is emptied, and the result says so.
- **VMs are never removed.** Nothing outside a VM can tell which of its images, containers
  and volumes matter. sparekit shows the size and the tool's own way to shrink it.
- **The recheck** looks again right before removal and refuses if the item changed state,
  was used, or is now kept. The command that removes it is built from that fresh look,
  never from the saved scan.

## Open questions
- Default scan roots: v0 uses `~/Developer`, `~/Projects`, `~/code` and `~/src`, if they
  exist. Is that right, or only what the user passes?
- Cursor: does it keep a record of which worktree an open chat uses? It wasn't installed
  on the test Mac, so nothing was checked. Until one is found, its worktrees go by the
  recency rule.
- Freed space is measured over the whole volume, so anything else writing at the same
  moment skews it, and APFS can release blocks a little later.
- Simulators: Xcode recreates its default simulators on some updates. Should empty ones
  (no apps, never booted) be grouped so they don't crowd the list?

## Build output and caches

| Item | Kept when | Removed with | Comes back |
|---|---|---|---|
| Build folder (`node_modules`, `target`, `.build`, `.venv`, `Pods`…) in a repo under the scan roots | the repo was worked on in the last 30 days (its index, HEAD, HEAD reflog or the folder itself), a process works in the repo, git doesn't ignore the folder, or git tracks a file in it | Trash | the next install or build |
| Xcode DerivedData, per project | built or opened in the last 7 days | Trash | the next Xcode build |
| Xcode device support, per OS version | it is the newest of its platform, or copied in the last 7 days | Trash | Xcode copies it from the device |
| Package caches (Homebrew, npm, pnpm, Yarn, CocoaPods, pip, uv, Go, Gradle, Cargo) | always | never: each row gives the tool's own command | the next install |

- Only main checkouts are walked (a folder with a `.git` directory), up to 4 folders deep,
  never into a nested repo or worktree; agent worktrees are the worktree module's.
- Repos worked on in the last 30 days are counted and skipped, not measured: on the test
  Mac that was 127 of 200 build folders, and measuring them doubled the scan time.
- Build folders under 20 MB aren't listed.
- Package caches stay report-only: each tool's own clean command knows what is in use,
  and sparekit can't.

## Restore

`sparekit restore` reads the log. Nothing is overwritten: if anything is at the original
path, it refuses.

| Removed | Comes back | How |
|---|---|---|
| Worktree | its checked-out files and the copied-out ignored files; not its build folders | `git worktree add <path> <branch>`; detached at its last commit if the branch is gone |
| Android emulator or image, build folder, DerivedData, device support | as it was | moved back from the Trash, while it is still there |
| Simulator or runtime | no | `simctl delete` is final: Xcode makes a simulator or downloads a runtime again |
