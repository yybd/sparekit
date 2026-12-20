# Design

## Shape

One tool, built from modules. Each module knows one kind of item: how to find it, how to
classify it, how to explain it, and how to remove it safely. A shared core keeps the
deletion log, the last scan and a lock, and every surface sits on top of that core.

```
 sparekit (CLI, --json)    sparekit-mcp (MCP, stdio)       the desktop app 
            \                       |                       /
             +----------- sparekit-core (Rust) -----------+
                       modules · scan · log · lock
```

**The desktop app.** One app runs everything: the engine, the scheduled scans
and the MCP server that agents connect to. Its window *is* the live page (`page.html`),
so there is one interface to keep. The details are in "The desktop app" below.

**Extending it.** Each family of items is a provider, each coding agent is a file, a tool
sparekit doesn't know can claim a folder, and every question asked of the system is in one
place. How the parts fit, where each rule lives and the words used for them are in
[architecture.md](architecture.md); a provider's format in detail is in [providers.md](providers.md).

State lives in `~/Library/Application Support/sparekit/` (the folder and its files are open
to this user only): `last-scan.json`, `log.jsonl`,
`lock`, `saved/<id>-<time>/`, the copied-out ignored files of removed worktrees, and
`claims/`, where other tools say which folders they use.

## Modules, in order

1. **Agent worktrees** (v0): `<repo>/.claude/worktrees/*`, `~/.cursor/worktrees`,
   `~/.codex/worktrees`, `~/.gemini/antigravity/worktrees`, and any worktree that `git worktree list` reports under a scan root.
2. **Simulators, emulators and VMs**: iOS simulators and runtimes, Android emulators and
   system images, and VM disks (Colima, Lima, Docker Desktop, OrbStack, Podman, Parallels, UTM). These are
   the largest items that general cleaners only flag. See below.
3. **Build output and caches**: Xcode's DerivedData and device support files, the build
   folders of repos nobody has worked on for a while, and package caches (shown with the
   tool's own command, never removed). Old versions of developer tools, and Xcode's
   archives (shown only), sit here too. See below.
4. **AI models and agents' data**: downloaded models, and what coding agents keep (shown
   only). See below.
5. **Forgotten processes**: emulators, simulators and servers left running. Memory, not
   disk, so a list and a command of their own. See below.

## Classifying a worktree

| Field | How |
|---|---|
| size | Allocated blocks. Hard-linked and cloned blocks are counted in every place that has them. |
| frees at least | What removing it is sure to give back. See "What removing really frees" below. |
| branch | `git worktree list --porcelain` |
| merged | `git rev-list --count <default>..HEAD` is 0. Squash merges are caught with `git cherry`. |
| dirty | `git status --porcelain` is not empty |
| in use | A process works inside the worktree, runs from it, or has a file in it open (`lsof`), plus running Claude Code processes from `~/.claude/sessions/<pid>.json` (which name the session). If processes can't be listed, nothing is removable. |
| held by a session | See "Sessions that hold a worktree" below. |
| locked | `git worktree list` says `locked` |

## What removing really frees

A size says how big a thing looks, not what deleting it gives back. pnpm's hard links and
APFS clones share their blocks with other files, so a folder of gigabytes can free almost
nothing. For everything that can be removed, the scan also works out **frees at least**:

- a file counts only its private blocks, as the file system reports them
  (`ATTR_CMNEXT_PRIVATESIZE`): those no other file shares;
- a hard-linked file counts only when all its names are inside the thing removed.

It is a lower bound. Blocks shared only among the files being removed are freed too, but
can't be told apart, so they aren't promised. Lower bounds can be added up, unlike sizes:
the total on the page and in the menu bar is their sum, with the size beside it. An item
that couldn't be measured adds nothing to that total.

Two things delay it: the Trash holds the space until it is emptied (the page
shows it on the disk bar and says how much there is and how much of it sparekit moved there;
without full disk access macOS hides the rest of the Trash, and the page says that only
this is counted, and doesn't ask for that access; sparekit never empties the Trash), and Time Machine's local
snapshots hold it until macOS deletes them. The scan counts those snapshots and says so.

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
  latest scan and rescans every 5 minutes. It listens on 127.0.0.1 only, answers only
  `Host: 127.0.0.1` or `localhost` (no DNS rebinding), and a rescan needs a custom header
  that no other web page can send. Its buttons only ask: the answer is given in a dialog of
  the system (see "Removing from the page").
- **The disk and the memory on top of the page are live**, read at every refresh (10 seconds),
  not at the scan. Memory is split as Activity Monitor does: in use (wired, programs' own and
  compressed), and available (free, and cached files, which macOS gives up when asked). Swap
  and the pressure level are macOS's own numbers. It is information only: sparekit offers no
  button that "frees RAM" (see "Forgotten processes").
- **The memory bar shows each part of the RAM** (programs' own, compressed, wired,
  available). The swap is on the disk, so it has a meter of its own under the RAM's, of the
  room set aside for it there. Each part opens the ten programs that hold most of it
  (`GET /api/memory`, with the page's header). A program is all its processes, an app's
  helpers counted as the app, by name only. It is read when a part is opened, not at every
  refresh: one `top` reads every user's processes. What the system doesn't say per process
  is said, not guessed: macOS gives no program's wired memory, and counts a program's
  compressed and swapped memory as one number, at its size before compression. What it
  takes of the RAM is estimated at the compressor's own ratio and marked ≈, its size before
  compression on hover. macOS writes many programs' compressed memory to the swap together,
  so the swap has no list there. Linux gives swap and nothing of zswap. A program's RAM
  is its resident size, shared pages counted in each, as its footprint leaves out some of
  what is compressed.
- The page builds every sentence from the scan's data (`scope`, `held.session`,
  `in_use[].kind`, `lease`, `parts`), so a language is one dictionary.
  Ten languages today: English, Spanish, French, German, Portuguese, Russian, Chinese, Japanese,
  Arabic and Hebrew. The first time it opens in the browser's language. Each language is one
  file, `src/lang/<code>.json`, with the words of the page, the menu and the dialogs, and a test
  fails when one lacks a text, a value or a list's line that English has. No native speaker
  has read the translations other than Hebrew yet. Arabic and Hebrew turn the page
  right-to-left, and paths and branch names stay left-to-right inside it.

## Safety rules — every module keeps them

1. **Remove only ids from the last scan.** An agent can't pass a path. The scan must be of
   this computer and from this version of the report, and an id that two things in it share
   removes neither.
2. **Recheck right before removing.** The item must still be clean, still not in use, and
   unchanged since the scan. And unchanged since the user was asked: every dry run gives a
   token of what it saw (the commit, the branch, the ignored files that would be copied;
   for other items their path and fingerprint), and a removal the user approved runs only
   if a fresh look gives the same token. A scan that came in while the question was open
   can't move the approval to something else.
3. **Use the owner's own tool to remove.** `git worktree remove` without `--force`, so git
   refuses anything it would lose. For other modules: Trash, or the vendor's command
   (`xcrun simctl`). On a machine with no trash, sparekit's own holding folder stands in
   for it ([below](#a-machine-with-no-trash)).
4. **Skip what is in use, dirty or locked.** Report it and say why. One exception, approved by
   the owner on 2026-12-15: uncommitted changes, or an open session that has been quiet for
   7 days, keep a worktree but not the git-ignored build folders inside it. See "Build
   folders inside worktrees".
5. **One removal at a time** across the CLI, the MCP and the app. That's what the lock is for.
6. **Log everything, and report freed space as measured** (free space before and after),
   not as the sum of `du`. The log is also what `restore` reads, so it comes first: a line
   saying what is about to be removed is written and synced to disk, and if that fails
   nothing is removed. The result is a second line. A first line with no second, whose
   worktree is gone, is a removal that was cut off; `restore` lists it like any other.
7. **The user confirms, not the agent.** The CLI asks y/N on a terminal and refuses without
   one. It had a `--yes` until 2026-12-18: a script or an agent with a shell could pass it
   as easily as a person, so it was taken away. The MCP server asks through elicitation when the client
   supports it, and otherwise through a dialog of the system (macOS's own; `zenity` on Linux). The app asks in a native dialog.
   The MCP server has no argument an agent
   could set to confirm on the user's behalf.
   The one exception, approved by the owner on 2026-12-18: on a machine no one sits at,
   `sparekit run-policy` removes what a policy file owned by root allows
   ([policy.md](policy.md)). It narrows, never widens, and only kinds that come back by
   themselves. No MCP tool and no button runs it.
8. **What no tool brings back is copied out first, or not removed.** Git-ignored files that
   aren't build output are copied before `git worktree remove`; too large to copy means kept.
   A folder named `build` or `dist` is build output by its name only, so the build folders
   of a worktree that would otherwise go are read for what no build makes (a `.env`, a
   signing key, a keystore, `local.properties`), and those are copied with the rest.
   Folders a package manager fills (`node_modules`, `.venv`, `Pods`) aren't read. Only a
   folder git ignores as a whole counts as build output on its name: when the folder has
   tracked files, git lists its ignored files one by one, and each is copied like any other
   ignored file (a finished package among them keeps the worktree). Each
   copied file is checked for its size. If git can't list the ignored files, or a build
   folder can't be read, the worktree is kept.
   A build folder that holds a finished package is kept too; see "Build output and caches".
9. **A process is asked to end, never killed**, and only if it is still the same process
   (pid and start time) and still idle. What can't be checked keeps it running. Its command
   line can hold secrets, so it is never saved, logged or shown. Nor is a name that holds
   one: a process can call itself anything, so only its program's name is taken from `ps`.
   An agent session is stopped only when it is quiet, and only by a person in the app or on
   the page; see "Sessions and their memory".
10. **A record that couldn't be read is not an empty record.** When a host's record of
   sessions is on the machine and can't be read (broken, or a version sparekit doesn't
   know), one of its sessions may be using any worktree, so none is offered until it reads
   again. A machine without that host has no record, and nothing is kept on its account.
   Only "not found" means the host isn't there; a record that can't be opened for any
   other reason (permissions, say) is a record that couldn't be read. The same holds for one
   session's own file: the worktree or scratch folder it may hold is kept. And for a date: when
   the last use of something can't be told, it is kept as "couldn't check".
11. **What may be in use is checked the same way everywhere.** One look at the machine's open
   files (`lsof`, at most a minute) serves a whole scan, and a fresh one serves each recheck:
   worktrees, build folders, DerivedData, device support, tool versions, models and scratch
   folders. A list that was cut off in the middle is no list. The only processes left out are
   sparekit's own, when they stand in a folder or read it; a program built under that name and
   run from the folder still counts.
12. **"Always keep" is about places, not spelling.** It holds through links, for anything under
   the path, for anything that holds the path, and for the files that go along with an item.

## Agents' scratch folders

Claude Code gives every session a scratch folder under the system's temp folder, and
nothing clears them until a reboot. Each session's folder is one item (`agent-temp`):

- kept while its session is running, or is open in the desktop app even with no process,
  when the folder's name is the session's id; and while a record of sessions can't be read;
- kept while any process works inside it or has a file in it open;
- kept for `recent_days` after the last change anywhere in it (every file is looked at;
  if one can't be read the folder is kept as "couldn't check");
- otherwise offered, and it moves to the Trash, so `restore` brings it back until the
  Trash is emptied.

Most of the space is in folders named by a number sparekit can't tie to a session. Those
go by the last change alone, and the item says so. What a scratch folder holds may be the
user's (a draft, a download), so removing it is never shown as "nothing of yours".

## Sessions and their memory

A scan lists every agent session that is running (Claude Code by its own session
records, the others by program name, or by the script when the program is `node` or
`python`, as with Gemini CLI and Aider) with the memory it and everything it
started hold, and the largest things it started that still run. A session is never a
forgotten process, and until 2026-12-17 sparekit stopped none. The owner then approved one
case, and nothing wider: a person may stop a **quiet** session of the Claude app. All of
this has to hold, at the scan and again right before the stop:

- its own record (`~/.claude/sessions/<pid>.json`) says `idle`, and has for
  `session_quiet_hours` (24); the record is of this process, by its start time. Any other
  status, one sparekit doesn't know included, counts as working;
- nothing it was asked to run is still running: no command of its shell tool, no dev server,
  and nothing that started more than three minutes after it, except its MCP servers and
  Claude Code's own `git`. It and what it started use under 2% CPU;
- it can come back: its conversation is on disk, and it is an open session of the Claude
  app. One opened in a terminal or an editor is closed there;
- sparekit doesn't run under it, and its folder isn't in `keep`.

How it goes is part of the rule. **Only the app or the page stops a session**, through the
system dialog: `sparekit stop` and the MCP server refuse its id, so no agent
can end another's session, or its own. None is ticked to begin with, and the group has no box
that ticks them all. It is asked to end (SIGTERM), never killed. What is lost is said before:
timers and watches it set, and remote control until it is opened again.

That a session stopped this way goes on with its whole conversation was checked with Claude
Code 2.1.325 and a local stand-in for the API: after SIGTERM while idle, `--resume` kept the
session's id and sent every earlier message.

Other agents are shown and no more. Codex and Antigravity serve all their conversations from
one process, and neither they nor the command-line agents keep a record sparekit can read of when a session
last worked.

## Four answers, two ways in

"Kept" used to hide three different things. Every worktree, item and process now carries
one of four answers (`outcome`):

- **candidate**: every check passed; it can go, and the row says what that costs.
- **protected**: something uses it or it holds work: an agent, a process, a session,
  uncommitted changes, recent use, or the user's own `keep`.
- **missing**: sparekit couldn't check something it needs (processes, a session record, a
  folder it can't read), so it doesn't offer it. Nothing says it is in use.
- **review**: nothing uses it and nothing is unknown, but removing it isn't sparekit's
  call: a finished package, a locked worktree, a cache its own tool cleans.

In use wins over unknown, and unknown over review, so an answer never understates.

### The page

It opens on the question people come with: what can go.

- **What can go**: every candidate of every kind in one list, grouped by kind or by project,
  each with a tick. A group is one line until it is opened: its name, how many, how many of
  them are ticked, what removing costs and what it gives back. Ticked to begin with: only what goes to the Trash or downloads again and
  holds nothing of the user's. A worktree, a simulator, an emulator with its apps or an
  agent's scratch folder waits for the user's own tick. The one button names how many are
  ticked and what they give back, and sends exactly those ids; the question and its answer
  are still the system's dialog.
- **What stays, and why**: one line for each reason (`stays` on every item), with how many,
  how large, and what would free them. When only recent use keeps something, `ready_in_days`
  says when it can go. The reason shown is the one that moves last: a build folder used
  yesterday that also holds a signed package is listed under the package, not under "used
  recently". A worktree's line counts its size without the build folders listed on their own.
- Memory and processes, the history, the rules and the agent's commands are screens of their
  own. What went and what stayed after a request shows where it was asked, with the way back.

By project, a repo stands with its worktrees and its build output. A worktree's project is
its repo. The project is always worked out, whichever grouping is open, because that is how
shared work is protected.

## The receipt

"Your work is kept" and "it came back" are checked, not promised. Right after a removal
sparekit looks, and writes the result of each check to the log with the removal:

- a worktree: the folder is gone, its last commit is still in the repo, its branch still
  points at it, and the copy holds every git-ignored file that was copied out;
- build output: the folder is gone, and `git status` of its checkout is the same before
  and after, entry for entry.

Right after a restore: the worktree is there, at the commit it had (if its branch moved on
since, the check fails and says where it is now), on its branch, and every copied file is
back with the size it had; what went to the Trash is where it was. A check that fails is
reported as failed; it never turns a result into a success. `sparekit receipt` lists
every removal with its measured free space, its checks and whether it came back.

## Who depends on a folder

Two agents often share one checkout, and one of them finishing says nothing about the
other. Every worktree, and every build folder by its checkout, carries `holders`: each
process whose working folder is inside it, named by the nearest agent or app above it in
the process tree (Cursor, Claude Code, Codex, Terminal…), each Claude desktop session that
leases it and each open Codex thread, Antigravity conversation or Cursor chat in it. A holder is working (a process is there now),
open (a session record active today), quiet (an open record, no process, not active
today) or finished (archived). When one agent is quiet or finished and another is at
work, the page and `explain` say so in one line.

The list explains; it decides nothing. What keeps a folder is still the rules above, and
they are stricter: any process in a checkout keeps its build folders, whoever owns it.
Agents with no record sparekit reads (Gemini CLI, Windsurf) appear only while they have a
process in the folder.

What sparekit knows of each agent:

| agent | running sessions | conversations that hold a worktree | stopping a quiet session |
|---|---|---|---|
| Claude Code, Claude app | yes, with their state | yes | a person, in the app |
| Codex | yes | yes (`state_<n>.sqlite`) | no record says it is quiet |
| Antigravity, `agy` | yes | yes (`conversation_summaries.db`) | no record says it is quiet |
| Antigravity IDE | yes | no list of its own: the recency rule | no |
| Cursor (Grok Build) | `cursor-agent` only: the app works inside its own window | yes (`state.vscdb`) | no |
| Gemini CLI, Aider, opencode, Amp, Copilot CLI | yes | the recency rule | no |

An agent's shell command left behind is recognized only for Claude Code: the others' look
like any other `zsh -c`, so they aren't offered.

## Each kind explains itself

Decided by the owner on 2026-12-17. The page's Rules screen has "How it works" for each type:
where the last scan looked and what it couldn't check, then a row for each kind (when it is
offered, how it goes, how it comes back), then what always stays whatever the settings say.
The numbers in the sentences are the settings as they are now. The kinds are the core's
`KINDS`; a test fails when a kind or a threshold has no words, and a debug
build stops on a kind that isn't in the list.

## The user's rules

Decided by the owner on 2026-12-16: every rule sparekit decides by is visible, and the
developer can change it. `settings.json` in the state folder holds what they changed:

| Key | Default | What it sets |
|---|---|---|
| `recent_days` | 7 | how long a worktree no session record covers, or a scratch folder, is kept after its last change |
| `device_days` | 7 | how long a simulator, its runtime or an emulator is kept after its last use |
| `tool_days` | 7 | the same for DerivedData, device support and versions of tools |
| `worktree_build_days` | 7 | how long a kept worktree must be quiet before its build folders are offered |
| `build_stale_days` | 30 | how long a repo must be untouched before its build folders are offered |
| `dialog_on_x11` | true | Linux: ask in a dialog on an X11 screen too. `false`: under Wayland only, where no other program can press the button |
| `hold_days` | 30 | on a machine with no trash: how long a removed thing waits before it is deleted (never under 1) |
| `model_idle_days` | 30 | how long a downloaded model is kept after it was downloaded or last known to be read |
| `min_process_hours` | 24 | how long a forgotten process must have run |
| `session_quiet_hours` | 24 | how long an agent session must be quiet before a person can stop it |
| `save_limit_mb` | 100 | how much of a worktree's local files is copied out before it goes |
| `min_build_mb` | 20 | build folders, models and scratch folders under this aren't listed |
| `keep` | none | paths that are never offered, whatever else says |
| `local_files` | none | more names (`*.sqlite`) of files in build folders that are copied out |
| `roots` | none | the folders to scan when none is named |
| `skip` | none | parts of the scan to leave out: devices, caches, ai, processes |

Three limits:

1. **Only a person changes them.** The file is edited by hand, or on the page: Rules →
   Advanced, off until it is ticked (asked for by the owner on 2026-12-17). The page
   has the seven thresholds, 1 to 3650; the rest, and a 0, are for the file. A change that
   keeps more than now is saved at once. One that offers more than now, compared with the
   value it has and not with the default, is saved only after a yes in a dialog of the
   system, like a removal, because a program that could lower a rule by itself would be
   halfway to confirming for the user. Each change is a line in the log (`rules-changed`),
   and the rest of the file is kept.
   The MCP server has no tool that writes it; its `scan` arguments and the CLI's flags can
   ask for more caution than the file, never for less. An agent that could lower a rule and
   then ask for the removal would be confirming for the user (safety rule 7). An agent
   with shell access can still edit a file: sparekit isn't a sandbox, and says so.
2. **Three checks have no switch**, because without them there is nothing to restore and
   nothing to explain: a worktree with uncommitted changes or a process in it is kept, a
   record that couldn't be read blocks, and nothing is removed without its line in the log.
3. **Every change stays visible.** Each scan carries every threshold with their value,
   default and whether the user changed it; a change that offers more than the default is
   marked as such. The page lists them under "The rules, and what you changed", the CLI in
   `sparekit rules` and at the end of `scan`.

A settings file that is there and can't be read (bad JSON, an unknown key, a relative path)
changes nothing and stops every removal: its rules may have been stricter than the defaults.

Not yet settable: which folder names count as build output.

`recent_days` used to decide for devices and tools too. A file that raised it and doesn't name
the other two keeps all three raised; one that lowered it lowers only its own. Moving it on
the page writes the other two down as they are.

## Sessions that hold a worktree

A session can hold a worktree with no process inside it: a Claude desktop session that is
open but idle has no running process, and removing its worktree breaks it.

- **Claude desktop app:** it keeps a registry of the worktrees it made,
  `~/Library/Application Support/Claude/git-worktrees.json`, where each entry has
  `leasedBy: local_<session id>`. The session's own file,
  `claude-code-sessions/*/*/local_<id>.json`, says `isArchived`. A worktree leased by a
  session that isn't archived is **held, however old it is**. A worktree whose session is
  archived is judged on the other rules, the recency rule among them. On the test Mac, 17 of 23 leased worktrees had
  not been touched for more than 7 days: a recency rule alone would have offered them
  for removal.
- This is the app's private data, not a published API. sparekit reads it only at schema
  version 2. Another version, or a file it can't parse, is reported in the scan, and
  keeps every worktree (safety rule 10). Before 2026-12-16 they fell back to the recency
  rule, which offered a worktree of an open session once its files were a week old.
- **Codex:** its data folder holds `state_<n>.sqlite`, whose `threads` table gives each
  thread's `cwd`, `title`, `updated_at` and `archived`. A thread that isn't archived and
  works inside a worktree **holds** it, however old. sparekit reads the newest
  `state_<n>.sqlite` with the SQLite linked into it, read-only. When that open fails it reads
  the file as it stands (`immutable=1`) only if the write-ahead log beside it is empty: the
  one open thread may be in the log and not yet in the file, and a list read without it
  came out "read, nothing open". Since 2026-12-18 that is a list that couldn't be read, and
  keeps every worktree, like a file it can't read at all. Private data like the desktop
  registry: read only while the columns above exist.
- **Antigravity:** its app and its `agy` command each keep a `conversation_summaries.db`,
  with much the same conversations. A conversation one list marks archived is archived only
  while no other list shows it later than that: one taken up again from the command is
  open. A time that can't be read may be later. Times are read with their zone.
- **Cursor** (called Grok Build since 2026-11-30): `User/globalStorage/state.vscdb` lists each
  chat in `composerHeaders` (with `isArchived`), and the chat's own data names its worktree
  (`gitWorktree.worktreePath`, or `reservedWorktree` once its changes were applied). The same
  rule: an open chat holds it, and a list that can't be read keeps every worktree. A Cursor
  that keeps chats without that list has chats sparekit can't place, which is a list that
  couldn't be read; one with no chat at all says nothing. The fields were read from the code
  of version 3.35.4 and its database, not yet from a chat that ran in a worktree.
- **Since 2026-12-18 each holder is a file** in `holders/`, which says only whether its list
  is absent, unreadable or read, and where its open conversations work. The rules above
  are the engine's, the same for every agent.
- **More than one session on a worktree:** every open session that names it counts. The one
  that worked last says how quiet the worktree is, for its build folders too, and one whose
  time can't be read counts as the last. Before 2026-12-18 one session stood for the
  worktree (the desktop app's if there was one), so a quiet lease hid a thread that worked
  today.

### Where knowing an agent frees something

An agent's record mostly adds a reason to keep. In two places it takes one away (there were three), and each
is the engine's own rule, not the record's:

1. ~~A worktree whose desktop session is archived is not held by the recency rule either.~~
   Taken away on 2026-12-18 by the owner: archiving ends that session's hold and nothing
   else, and a worktree worked in since is kept by the recency rule.
2. A worktree a session holds counts its quiet days from git's reflog, not from the dates of
   its files.
3. A shell that an agent started and left is a process that can be asked to end.

Another needs the owner's word, like any change that offers more for removal.
- **Everything else** (Claude Code CLI worktrees, Gemini CLI): no host record was found.
  A worktree touched in the last N days (default 7, `--recent-days`) counts as held, and
  the scan says why. "Touched" is the newest of the worktree folder, its index, its HEAD
  and its HEAD reflog.

## Build folders inside worktrees

A worktree that has to stay often holds tens of gigabytes of `target` and `node_modules`.
Those can go without it (kind `worktree-build`, moved to the Trash, back with `restore`).
Every condition has to hold, at the scan and again right before the removal:

- The folder has a known build name, git ignores it and tracks nothing in it, it isn't a
  symlink, and no git repo sits anywhere inside it. The one repo allowed (approved by the
  owner on 2026-12-15) is a Swift package its package manager downloaded: in a `checkouts`
  folder, with a remote, no changed or untracked file, no stash, and no commit its remote
  and tags don't have, the reflog included. If any of that can't be read, the folder is kept.
- No process works in the worktree, runs from it or has a file open in it, and no agent
  session runs in it. If that can't be checked, the folder is kept.
- Nobody worked there for 7 days. That is the newest of: the worktree's folder, its HEAD, the last
  entry in its HEAD reflog, every changed, untracked or ignored file that isn't build output,
  the build folder's own upper levels, and the last activity of the session that holds it. If
  one of them can't be told, the folder is kept. The date of the index isn't proof of work: an
  app running `git status` rewrites it (on the test Mac, in 11 idle worktrees on the same
  day). It still counts, as in the recency rule, for a worktree no host record covers. No flag and no agent tool lowers the 7 days; only the user's own settings file does, and the scan then says so (see "The user's rules").
- The worktree isn't locked in git.
- It holds no finished package and no file a build doesn't make. See "Build output and caches".

Uncommitted changes and an open, quiet session don't keep it: neither is touched, and the
session builds or installs again. Both are named in the item, so the person deciding sees
them. The build folders of a worktree that is removable whole aren't listed, as they go with
it. The totals count a listed folder once, as itself and not again in its worktree. Taking a
folder out leaves its parent's date as it was, so it doesn't pass for work on the worktree.

## Simulators, emulators and VMs

Each is an `item` in the scan: a kind, a key, a size, the last time it was used, and its
reasons, costs and how it comes back as structured facts (`code` and values), so the CLI
words them in English and the page in any language.

| Kind | Found from | Kept while | Removed with | Loses |
|---|---|---|---|---|
| iOS simulator | `xcrun simctl list devices -j` | running, or used in the last N days | `xcrun simctl delete <udid>` | nothing of yours. One with apps, or pictures beyond the samples, is left for the user to decide: deleting it is final |
| Simulator runtime | `xcrun simctl runtime list -j` | a simulator on it runs or has apps; used in the last N days; simctl says not deletable | `xcrun simctl runtime delete <id>` | nothing of yours: a download. Empty simulators on it stop working until it is back |
| Android emulator | `~/.android/avd/*.ini` and `*.avd`, when the folder has an emulator's `config.ini` (an `.ini` can point anywhere) | running (its `-avd` command line, or the pid in its lock file); used in the last N days | moved to the Trash with its `.ini` | its apps, their data, snapshots |
| Android system image | `<sdk>/system-images/*/*/*` with a package file | an emulator boots from it | moved to the Trash | nothing of yours: a download |
| VM | the tool's disk folder; for Parallels and UTM each `*.pvm`, `*.macvm` or `*.utm` in their default folder | always: shown only | never | every image, container and volume; for Parallels and UTM the whole computer |

- **Simulator sizes** are what simctl reports (`dataPathSize`); walking 100 GB of simulators
  on every scan would make the page's rescans too slow. Everything else is allocated blocks.
- **"Used"** is simctl's `lastBootedAt` or the newest of the simulator's `device.plist` and
  data folder; for a runtime its `lastUsedAt`; for an emulator the newest file in its folder.
- **Android goes to the Trash** because `sdkmanager` and `avdmanager` are often not
  installed (Android Studio doesn't install the command-line tools by default), and the
  Trash can be undone. The space comes back when the Trash is emptied, and the result says so.
- **VMs are never removed.** Nothing outside a VM can tell which of its images, containers
  and volumes, or files, matter. sparekit shows the size and the tool's own way to shrink it.
  A Parallels or UTM machine kept outside the default folder isn't listed.
- **The recheck** looks again right before removal and refuses if the item changed state,
  was used, or is now kept. The command that removes it is built from that fresh look,
  never from the saved scan.

## The desktop app

**Status: approved by the owner on 2026-12-15; a first macOS version is built**
(`crates/sparekit-app`, built with `build-app.sh`). It can remove, since 2026-12-16; it is not released.

### The shell: Tauri 2

A new crate, `crates/sparekit-app`, links `sparekit-core` and opens the page in the
system's own web view (WKWebView on macOS, WebView2 on Windows). No JavaScript build, no
second UI.

| Option | For | Against |
|---|---|---|
| **Tauri 2** (chosen) | Rust, like the core; window, menu bar item, bundle, signing and a Windows installer in one tool; the same shell later on Windows | a large dependency tree in `Cargo.lock` |
| `wry` + `tao` directly | fewer crates | bundling, menu bar and installer by hand |
| Swift app around the CLI | smallest on macOS | a second language, and nothing of it carries to Windows |
| Electron | familiar | ships a browser to show one page |

The app crate stays out of the workspace's `default-members`, so `cargo build` and
`cargo test` for the CLI and the MCP server stay as fast as today.

### The window

- The app calls the core's `web::start`, as `sparekit serve` does, and opens the window on
  that `http://127.0.0.1:<port>/`. The page, its API and its protections (loopback only,
  the `Host` check, the rescan header, the key) are the same ones.
- The page gets **no access to the app's native side**: Tauri gives a page loaded from a
  URL no commands unless they are granted, and none are. The window doesn't leave its own
  address; any other link opens in the browser.
- **Removing from the page** (asked for by the owner: in the window on 2026-12-16, in any
  browser on 2026-12-17; the core's `ask.rs` and `web.rs`). The page is the one interface,
  in the app's window and in a browser alike. It only asks: `POST /api/act` with a verb
  (`remove`, `stop`, `restore`) and ids. The process that serves the page runs a fresh dry
  run, opens a dialog *of the system* with what is left of the ids, what each one holds and
  what it costs, and only the user's answer there calls `remove`, which checks each item
  once more. The page can't answer the dialog. Items go one at a time, so quitting the app
  waits for the one being removed and starts no other.
  - **Who may ask.** Each run of the server makes a random key and writes it into the page
    it serves; a request must carry it in a header. Another web site can't read the page
    (no CORS), can't send the header (a preflight this server never grants), and can't reach
    the server under another name (the `Host` check); a request that names a foreign
    `Origin` is refused. Another program of the same user could read the key, and gets
    what the page gets: a dialog.
  - **Who answers.** The app shows its own alert: Return does nothing and Escape cancels.
    `sparekit serve` and the MCP server's page show an alert through `osascript`, with the
    words passed as arguments, never as script: Cancel is the default button, and an alert
    nobody answers in ten minutes is a no. It holds the first ten items in full and counts
    the rest, which the page lists.
  - **Which agents are connected.** The page looks in the settings of Claude Code, Codex,
    Antigravity and Cursor for sparekit's MCP server, and offers the command only to one that lacks it. It
    reads those files and never writes them, and passes on nothing but a yes or a no.
  - **Nobody to ask.** Over SSH, or off a Mac, the page gets no key and shows the commands
    for the terminal and the agent instead of buttons, as it did before.
  - A dialog says each loss in the page's own words for it, in the page's language.
  - The app's dialog is a window of its own (`sparekit-app/src/dialog.rs`), native and out of the
    page's reach. What happens comes first: deleted right away, worktrees, the Trash. What all
    of a group share is said once, a loss of the user's own is red, Return does nothing and
    Escape cancels. A page outside the app asks with the system's alert, with the same words.

### Scans on a timer

Almost all of a scan is system time spent walking trees. Three things keep it short:

- **One call for many files** (`list.rs`): `getattrlistbulk` gives the name, size, age, links
  and unshared bytes of a folder's files together. When it doesn't answer for every entry,
  the folder is read the slow way, with the same answers; a test compares the two.
- **What stays keeps its size for 6 hours**, as long as nobody used it since. Its size
  decides nothing. What can go is measured in every scan, and every check that decides
  whether something can go runs in every scan. The details of an item say when an older size was measured.
- Worktrees, repos and build folders are checked several at a time.

On the test Mac (538 items) that is a minute or two for the first scan and under a minute
after it. Every 5 minutes is fine for a page someone is watching and wrong for an app that
is always there. So:

- every **5 minutes while the window is open**, as today;
- every **hour when only the menu bar item is there**;
- right away from "Scan now", and when the window opens on a scan older than 5 minutes.

### The menu bar item

Its title is the total that is safe to remove ("189 GB"). Its menu: how many items that is
and when they were measured, Open sparekit, Scan now, Copy the Claude Code command, Quit.
Nothing in it removes anything. It reads `last-scan.json`, so a scan by the CLI or an agent
updates it too. It speaks the system's language, when it is one of the page's.

Closing the window leaves the app in the menu bar, without a Dock icon; Quit ends it. It
doesn't start at login in the first version.

### The MCP server

Agents start an MCP server themselves, as a process they talk to over stdio, so the app
can't *be* that process. It ships it: `sparekit-mcp` and the `sparekit` CLI sit inside the
bundle, next to the app's own binary, at the same version as the engine.

- The page's "connect" line shows the bundled server's real path, with a copy button:
  `claude mcp add --scope user sparekit -- /Applications/sparekit.app/Contents/MacOS/sparekit-mcp`.
  The app doesn't edit any agent's settings itself.
- **One page and one timer.** Today every agent session that scans starts its own page, on
  its own port, with its own 5-minute scans. With the app running, the MCP server gives
  the app's link and starts nothing. The app writes its address to `page.json` in the state
  folder; the server checks that a sparekit page with the same state folder really answers
  there before using it, and otherwise starts its own as today. It checks on every call, so
  quitting the app doesn't leave a dead link.
- Removal through the MCP keeps asking as it does now (elicitation, or the system dialog),
  and works with the app closed.

### Writing to us

Asked for by the owner on 2026-12-17. The page ends with two links, "Report a problem" and
"Suggest a change", and the menu bar item has "Contact Support…". Each opens the user's own
mail program on a message to `support@bdtech.app` with the subject
`sparekit <version> — Support` (or `— Feedback`), the name first and in English in every
language. sparekit sends nothing itself. The message starts with the version, the macOS
version and the surface, and nothing about the machine's files: no path, no item, no log.
The links are made by the core (`contact.rs`) and come to the page with its state; the app's
window opens a link only when it is a mail to that address.

### What the first version leaves out

- Restoring from the window (the CLI and the MCP server do it), starting at login, automatic updates.
- A public release. The first build is for this machine, signed ad hoc. A release needs a
  Developer ID signature and notarization, which is a separate step. It can't go in the Mac
  App Store: the sandbox forbids `lsof`, `simctl` and reading other apps' folders.
- The menu bar item opens on a click, but not through the accessibility press action (seen
  with System Events), so VoiceOver may not open it. The same commands should also be in
  the app's own menu.
- macOS may ask once whether sparekit may read other apps' data (Docker's, OrbStack's and UTM's
  folders): it asks per app, and an app isn't covered by what the terminal was allowed.
- An app opened from Finder doesn't see the shell's variables, so a custom `ANDROID_HOME`
  isn't known to it; the default SDK folder is.

Windows is not part of this; what it needs is in [windows.md](windows.md).

## Open questions
- Default scan roots: v0 uses `~/Developer`, `~/Projects`, `~/code` and `~/src`, if they
  exist. Is that right, or only what the user passes?
- Cursor: a chat that really ran in a worktree hasn't been seen yet (see above).
- Freed space is measured over the whole volume, so anything else writing at the same
  moment skews it, and APFS can release blocks a little later.
- Simulators: Xcode recreates its default simulators on some updates. Should empty ones
  (no apps, never booted) be grouped so they don't crowd the list?
- Processes through holders: what makes a session stoppable is written in `procs.rs` for
  Claude alone. A proposal, not approved: [proposal-process-holders.md](proposal-process-holders.md).

## Build output and caches

| Resource | Kept when | Removed with | Comes back |
|---|---|---|---|
| Build folder (`node_modules`, `target`, `.build`, `.venv`, `Pods`…) in a repo under the scan roots | the repo was worked on in the last 30 days (its index, HEAD, HEAD reflog or the folder's upper levels), a process works in the repo or has a file in the folder open, git doesn't ignore the folder, git tracks a file in it, or it holds a git repo, a file no build makes, or a finished package (below) | Trash | the next install or build |
| Xcode DerivedData, per project | in use, or built or opened in the last 7 days | Trash | the next Xcode build |
| Xcode device support, per OS version | it is the newest of its platform, or copied in the last 7 days | Trash | Xcode copies it from the device |
| Tools' caches (Homebrew, npm, pnpm, Yarn, CocoaPods, pip, uv, Go modules and builds, Gradle, Cargo, Maven, Bun, SwiftPM, JetBrains, Cypress, Puppeteer, Bazel, Hugging Face datasets, and the simulators Xcode keeps for previews and tests) | always; listed from the size floor up | never: each row gives the tool's own command, when it has one | the next install or build |

- Only main checkouts are walked (a folder with a `.git` directory), up to 4 folders deep,
  never into a nested repo or worktree; agent worktrees are the worktree module's.
- Build folders of repos worked on in the last 30 days are listed as kept, with their size.
  They used to be skipped to save scan time, which hid the largest folders on the test Mac.
- Build folders under 20 MB aren't listed.
- **A build folder with a finished package in it is kept**: a `.dmg`, `.pkg`, `.ipa`, `.aab`,
  `.apk`, `.xcarchive`, `.msi`, `.msix`, `.deb`, `.rpm`, `.AppImage` or `.exe`, a signed `.app`, a
  `.dSYM`, or a `.zip` with a version in its name, at any depth. A rebuild makes
  another one, not the signed copy that shipped. The item names up to three, and moving them
  out frees the folder. Debug builds and Gradle's intermediate files don't count, nor does
  anything in a folder of downloads (`node_modules`, `Pods`, Swift `checkouts`…). A folder that
  can't be read whole is kept. The same holds for build folders inside worktrees, and for a
  worktree that would go whole: `git worktree remove` deletes its build folders for good.
  DerivedData isn't checked: Xcode puts archives elsewhere.
- **A build folder with a file no build makes is kept** (a `.env`, a signing key, a name from
  `local_files`). A worktree that goes whole has them copied out; a folder that goes alone to
  the Trash would take them along, so moving them out is left to the person.
- Nothing is offered when removing it frees nothing, or under 5% of its size and less than
  the size floor: the rest is shared with files that stay. Nor when it is on another disk
  than the Trash, where it couldn't be moved.
- Package caches stay report-only: each tool's own clean command knows what is in use,
  and sparekit can't.

### Old tool versions and Xcode archives

| Resource | Kept when | Removed with | Comes back |
|---|---|---|---|
| Android NDK (`<sdk>/ndk/<version>`) | a Gradle file of a repo under the scan roots names the version; a repo builds native code without naming one; it is the newest; installed in the last 7 days | Trash | SDK Manager |
| Playwright browser | an install listed in Playwright's own `.links` folder asks for that build in its `browsers.json`; there are no links, or one can't be read; recent | Trash | `npx playwright install` |
| Rust toolchain | it is rustup's default, a folder override, or named by a repo's `rust-toolchain` file; no default is set; recent | `rustup toolchain uninstall` | `rustup toolchain install` |
| Gradle distribution (`~/.gradle/wrapper/dists`) | a repo's `gradle-wrapper.properties` names it; newest; recent | Trash | the wrapper downloads it |
| Android `platforms` | a repo's Gradle files name its API level; an Android project's level can't be read; newest; recent | Trash | SDK Manager |
| Android `build-tools` | a repo names the version or builds with its API level; an Android project names no version, so its Gradle plugin picks one; newest; recent | Trash | SDK Manager |
| Node version (nvm, fnm) | `.nvmrc`, `.node-version`, `.tool-versions`, `mise.toml` or Volta's pin in a repo matches it; the manager's default, or the default can't be read; a repo asks for an alias such as `lts/*`; npm packages are installed globally in it; newest; recent | Trash | the manager's install command |
| Claude Code version | the `claude` link points at it, or there is no link; a process has it open; newest; recent | Trash | `claude install <version>` |
| Python version (pyenv) | always: a virtual environment anywhere may be built on it | never | – |
| iPhone and iPad backup | always: it may be the only copy | never | nothing |
| Xcode archive | always: shown only | never | nothing: its dSYMs are the only way to read a shipped build's crash reports |

The recheck reads the repos again, so a project that started to need a version after the
scan keeps it. Toolchains that are links to someone's own build aren't listed.

## AI models and agents' data

| Resource | Kept when | Removed with |
|---|---|---|
| A model in the Hugging Face hub, LM Studio or Whisper's folder | a process has one of its files open (`lsof`), that couldn't be checked, or a file in it was read or written in the last 30 days (`model_idle_days`). A model in LM Studio's folder is only shown: nothing there tells a download from a model the user converted or trained | Trash |
| Conversations and data of Claude Code, the Claude app, Codex, Gemini, Cursor and AnythingLLM; Ollama's models | always: shown only | never |

- **Hugging Face's shared files.** Newer versions keep big files once, in `hub/blobs`, and
  each model links to them. The files only this model links to go with it and count in its
  size; files another model links to stay. A layout marked with another version is kept whole.
- Reads are recorded only roughly by the system, so a recent one keeps a model, and an old
  one proves nothing. That is why models go to the Trash.
- Ollama shares files between models in its own format, so only `ollama rm` is safe there.

## Forgotten processes

Not a "memory cleaner": macOS manages memory well by itself. This only finds programs
that nobody is using and that hold memory until someone ends them.

| Listed | Found by |
|---|---|
| Android emulator | a `qemu-system-*` process with `-avd` |
| iOS simulator | `xcrun simctl list devices booted` |
| Dev server, MCP server, Claude Code's shells | a known program whose starter has ended (its parent is launchd), that isn't one of launchd's own services and doesn't come from an app or the system |

It can be stopped only when it has run for 24 hours and:

- **simulators:** no window is open, and Xcode isn't building or testing;
- **emulators:** what started it has ended; it has no window (one started by Android Studio
  shows inside Studio's, so it counts as hidden only once Studio is gone); nothing but `adb`
  is connected to it; and it uses under 10% CPU;
- **the others:** no terminal holds it, no process under it is an agent, it has no open
  connection (except between its own parts) and uses under 2% CPU with everything under it.

A single look can fall between two bursts of work, so the scan also keeps the processor time
used so far, and the recheck refuses when it moved more than an idle program's would (1 second
and 0.5% of the time that passed; 10% for an emulator).

A server people also run for themselves and leave on (`http.server`, `uvicorn`, `flask`,
`rails`, `puma`, `serve`, `npm start`, `npm run preview`) is shown and left to the user.
Gradle's and Kotlin's daemons aren't listed: they always outlive what started them, and end
by themselves.

An unknown program is never listed: an orphan can also be someone's own server, started on
purpose. Stopping sends SIGTERM to the process, waits, and then to what is left of the ones
it had started. One that ignores it is reported as still running. Simulators go with
`simctl shutdown`. `sparekit stop` and the MCP's `stop` ask the user the way `remove` does,
and the log gets the program's name only.

## A machine with no trash

Approved by the owner on 2026-12-19. A server has no trash, and without one nothing that
"goes to the Trash" could ever be offered there. So where the system has no trash folder,
what would go to it goes to a folder of sparekit's own, `held` in its data folder
(`held.rs`). A machine that has a trash never uses it.

- **Each removal gets a folder named by its time** (`<seconds>-<process>`), made at the
  removal and readable by its owner only. A scan makes nothing.
- **Everything else is as with a trash**: the same disk only (`other_disk`), the plan
  logged before the move, all of it or none of it, and `restore` moves it back.
- **After `hold_days` (30) it is deleted.** This is the one place where sparekit deletes
  for good something that was the user's. It happens at the start of a removal, never in a
  scan. Deleted is only a real folder, directly in the holding folder, whose name is a
  removal's and whose time has passed: never a link, a file, a folder under another name,
  or a time ahead of the clock. Each deletion is written to the log first, and one that
  can't be written isn't made.
- **The item says so**: "sparekit holds it for 30 days and then deletes it", in place of
  the Trash's line, in the scan and before the removal.

- **The page says so too**: how much is held and for how many days, in place of the
  Trash's line, with a button that opens the folder.
- **`hold_days` is a rule like the others**, listed only on a machine that holds. Fewer
  days delete sooner, so on the page that change is saved only after the person says yes.
- **`sparekit held` lists it**: each removal's size, what is in it, and in how many days
  it is deleted. `sparekit held --empty` deletes all of it now, as emptying a trash does:
  only from a terminal, after a yes, each deletion logged first.

## Asking on Linux

Asked for by the owner on 2026-12-19. Where an agent's client can't ask (no elicitation),
and for the page outside a terminal, macOS shows a system alert. Linux shows a dialog of
`zenity` (`platform/linux.rs`):

- **Only `/usr/bin/zenity`, never by name**, and only when it is a file of root's that
  nobody else can write: a program of that name earlier in `PATH` would answer for the
  person.
- **Only with a screen** (`WAYLAND_DISPLAY` or `DISPLAY`) and never over SSH. With none,
  it refuses as before: a person answers in a terminal, or a policy does.
- **The button that removes is not the default.** Return and Escape answer no, and so do
  ten minutes with no answer, a dialog that couldn't be shown, and any option a version
  of zenity doesn't know.
- The words go in as arguments and are shown as written: no markup is read from them.

What this doesn't stop: on X11 any program of the same user can press a button in another
program's window, so an agent that set out to answer for the person could, as one that
fakes a terminal can. On Wayland it can't. The owner chose on 2026-12-19 to ask on X11
all the same, with a way to turn it off: `"dialog_on_x11": false` in the settings shows
the dialog under Wayland only. KDE's `kdialog` isn't used: in every form it has, Return presses the button
that does it ([linux.md](linux.md#what-macos-has-and-linux-doesnt-yet)).

## Restore

`sparekit restore` reads the log. Nothing is overwritten: if anything is at the original
path, it refuses.

The line written before a move to the Trash names where each part goes. When sparekit is cut
off before the result, what did move is listed and can be put back.

`git worktree remove` can delete the folder and then fail on its own record of the worktree.
An error from it is therefore not word that the files are still there. sparekit looks: a
folder that is gone is a removal, logged as one with what git said, and `restore` adds the
worktree again over git's leftover record. If the folder is there, the copy of its ignored
files is dropped only when every file of it is still in place, byte for byte; otherwise it
stays, and the result says where.

Every line of the log carries a version. A log that is there and can't be read is an error,
not an empty log, and so is one with lines of a newer sparekit.

The log says how many ignored files were copied out. When the copy is gone or holds fewer,
the list says the worktree can come back in part, and restoring it reports
`restored-partly` with what is missing, never `restored`.

| Removed | Comes back | How |
|---|---|---|
| Worktree | its checked-out files and the copied-out ignored files; not its build folders | `git worktree add <path> <branch>`; detached at its last commit if the branch is gone |
| Android emulator or image, build folder, DerivedData, device support, AI model, NDK, Playwright browser | as it was | moved back from the Trash, while it is still there |
| Simulator or runtime | no | `simctl delete` is final: Xcode makes a simulator or downloads a runtime again |
| Rust toolchain | no | `rustup toolchain install` downloads it again |
