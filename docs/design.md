# Design

*English · [עברית](he/design.md)*

What sparekit is, by the model in [model.md](model.md): the rules every part keeps, each
provider and its kinds, the checks that apply to every resource, the holders, the core, and
the ways in. The seven words (resource, kind, provider, check, holding, holder, core) are
defined there and used here with that one meaning. This page describes the system as the
model says it is to be; where the code doesn't match yet is listed once, in
[gaps.md](gaps.md).

## Shape

```
 sparekit (CLI, --json)    sparekit-mcp (MCP, stdio)       the desktop app
            \                       |                       /
             +----------- sparekit-core (Rust) -----------+
              providers · checks · holders · the core
```

- **Providers** find resources of their kinds, one provider for each source. A provider's
  format is in [providers.md](providers.md); adding one, or a kind, a check or a holder, is
  in [adding.md](adding.md).
- **Checks** find holdings: some on every resource, some on the kinds that choose them.
- **Holders** are what sparekit knows of one program: how to tell its processes, where it
  makes things, and how to read its records if it keeps any.
- **The core** asks the checks, decides, and is the only part that acts. It keeps the log,
  the last scan and a lock. How the parts fit is in [architecture.md](architecture.md).
- **The desktop app** runs the core, the scheduled scans and the MCP server agents connect
  to. Its window *is* the live page (`page.html`): the three interfaces are in
  [interface.md](interface.md).

State lives in `~/Library/Application Support/sparekit/`. The folder and its files are open
to this user only:

| File | What it is |
|---|---|
| `last-scan.json` | the last scan; a removal takes only ids from it |
| `log.jsonl` | every removal, stop, restore and change of the rules; what `restore` reads |
| `lock` | one removal at a time |
| `saved/<id>-<time>/` | the ignored files copied out of removed worktrees |
| `claims/` | claims: records in sparekit's own format, where programs it has no holder for say which folders they use |
| `settings.json` | the user's rules |
| `page.json` | the address of the app's page, when the app runs |

Other systems are in [systems.md](systems.md), [linux.md](linux.md) and
[windows.md](windows.md).

## Principle: nothing hidden

The motto, and it comes before every other rule: the user sees what sparekit searched, what
it would delete, and what that costs, before anything is deleted.

- **Every scan lists its sources**: the folders walked, the agents' folders, the programs'
  records read (and whether they could be read), the process check, and the rules of recent
  use.
- **Every worktree carries its parts**: allocated bytes per build folder (`node_modules`,
  `target`, `.venv`, `Pods`…) and "other files", each with how it comes back.
- **Ignored files that aren't build output** (`.env`, local settings) are listed by name.
  `git worktree remove` deletes them without `--force`, and no build brings them back, so
  sparekit copies them into `saved/` first (safety rule 8). On the test Mac 22 of 27 agent
  worktrees had such files, most of them a few kilobytes (`.claude/settings.local.json`,
  generated schemas): keeping them all would have made worktrees useless to scan, deleting
  them silently would have broken the motto.
- **One summary of the cost** (deletes / keeps / loses) is shown by `explain`, by the CLI's
  question, by the MCP confirmation and on the page.
- **A kind turned off is named** in the report and on the page
  ([model.md](model.md#2-kind)).
- **Every rule is visible**, with its value, its default and whether the user changed it
  ("The user's rules").

## Safety rules — every module keeps them

1. **Remove only ids from the last scan.** An agent can't pass a path. The scan must be of
   this computer and from this version of the report, and an id that two resources in it
   share removes neither.
2. **Recheck right before removing.** The resource must still have no holding, and be
   unchanged since the scan. And unchanged since the user was asked: every dry run gives a
   token of what it saw (the commit, the branch, the ignored files that would be copied;
   for other resources their path and fingerprint), and a removal the user approved runs
   only if a fresh look gives the same token. A scan that came in while the question was
   open can't move the approval to something else.
3. **Use the owner's own tool to remove.** `git worktree remove` without `--force`, so git
   refuses anything it would lose. For other kinds: the Trash, or the vendor's command
   (`xcrun simctl`). On a machine with no trash, sparekit's own trash stands in for
   it ([below](#a-machine-with-no-trash)).
4. **Skip what has a holding: in use, dirty or locked.** Report it and say why. One
   exception, approved by the owner on 2026-12-15: uncommitted changes, or an open session
   that has been quiet for 7 days, keep a worktree but not the git-ignored build folders
   inside it. See [the kind `worktree-build`](#worktree-builds-the-build-folders-inside-a-worktree).
5. **One removal at a time** across the CLI, the MCP and the app. That's what the lock is for.
6. **Log everything, and report freed space as measured** (free space before and after),
   not as the sum of `du`. The log is also what `restore` reads, so it comes first: a line
   saying what is about to be removed is written and synced to disk, and if that fails
   nothing is removed. The result is a second line. A first line with no second, whose
   worktree is gone, is a removal that was cut off; `restore` lists it like any other.
7. **The user confirms, not the agent.** The CLI asks y/N on a terminal and refuses without
   one. Its `--yes` was taken away on 2026-12-18 and is refused: a script or an agent with
   a shell could pass it as easily as a person. The MCP server asks through
   elicitation when the client supports it, and otherwise through a dialog of the system
   (macOS's own; `zenity` on Linux). The app asks in a native dialog. The MCP server has no
   argument an agent could set to confirm on the user's behalf.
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
   ignored file (a finished package among them keeps the worktree). Each copied file is
   checked for its size. If git can't list the ignored files, or a build folder can't be
   read, the worktree is kept. A build folder that holds a finished package is kept too
   (the kind `build-dir`).
9. **A process is asked to end, never killed**, and only if it is still the same process
   (pid and start time) and still idle. What can't be checked keeps it running. Its command
   line can hold secrets, so it is never saved, logged or shown. Nor is a name that holds
   one: a process can call itself anything, so only its program's name is taken from `ps`.
   An agent session is stopped only when it is quiet, and only by a person in the app or on
   the page ([the kind `proc-session`](#stopping-a-quiet-session-of-the-claude-app)).
10. **A record that couldn't be read is not an empty record.** When a program's records of
   sessions are on the machine and can't be read (broken, or a version sparekit doesn't
   know), one of its sessions may be using any worktree, so none is offered until they read
   again. A machine without that program has no records, and nothing is kept on their
   account. Only "not found" while no process of the program runs means it isn't there; records that can't be opened
   for any other reason (permissions, say) are records that couldn't be read. The same holds
   for one session's own file: the worktree or scratch folder it may hold is kept. And for a
   date: when the last use of a resource can't be told, it is kept as "couldn't check".
11. **What may be in use is checked the same way everywhere.** One look at the machine's open
   files (`lsof`, at most a minute) serves a whole scan, and a fresh one serves each recheck:
   worktrees, build folders, DerivedData, device support, tool versions, models and scratch
   folders. A list that was cut off in the middle is no list. The only processes left out are
   sparekit's own, when they stand in a folder or read it; a program built under that name and
   run from the folder still counts.
12. **"Always keep" is about places, not spelling.** It holds through links, for anything under
   the path, for anything that holds the path, and for the files that go along with a
   resource.

Three of these have no switch in the settings, because without them there is nothing to
restore and nothing to explain: a worktree with uncommitted changes or a process in it is
kept, records that couldn't be read are an unknown holding, and nothing is removed without
its line in the log.

## Providers and their kinds

Each kind has one action from the core's closed list (show, trash, vendor, stop, worktree);
the action allows its methods. Each kind chooses its checks, with their parameters
([model.md](model.md#2-kind)). A check only one kind needs may live with its provider; it
is still a check, and the core asks it like any other ([model.md](model.md#4-check)). Every
kind also gets, without saying so, the [checks that apply to every
resource](#checks-that-apply-to-every-resource). Each resource carries its reasons, costs
and how it comes back as structured facts (`code` and values), so the CLI words them in
English and the page in any language.

**Each provider documents itself in its own file** ([adding.md](adding.md#documenting-a-module)):
what it reads, what it finds when that is absent or can't be read, what it doesn't see, and
its tests. Each kind's line says where it is found from and the owner's word on it; what it
loses, how it comes back and what can't, in its declaration. The holdings are its checks',
each documented in `checks.rs`. The modules view and `sparekit modules` list them all. What
stays here belongs to no one provider.

### Worktrees

`src/worktrees.rs`: the worktrees git lists under the scan roots, and those where holders say
their programs make them. One kind, `worktree`, removed by the core's transaction
([Removal](#removal)).

### Worktree builds: the build folders inside a worktree

`src/worktree_builds.rs`: the build folders of a worktree that stays, found by the worktrees
provider. One kind, `worktree-build`, to the Trash.

### Caches

`src/caches.rs`: build folders of repos under the scan roots, Xcode's folders, tools'
versions and caches; fourteen kinds.

### Devices: simulators, emulators and VMs

`src/items.rs`: simulators, their runtimes, Android emulators and images, and VMs; five
kinds. VMs are only shown.

### AI models and agents' data

`src/ai.rs`: models in the Hugging Face hub, LM Studio and Whisper's folders, and what
holders say their programs keep; two kinds.

### Agents' scratch folders

`src/agent_temp.rs`: the scratch folder Claude Code gives each session; one kind,
`agent-temp`, to the Trash. What it holds may be the user's, so removing it is never shown
as "nothing of yours".

### Across providers

- **A finished package** (`release_files.rs`) is a `.dmg`, `.pkg`, `.ipa`, `.aab`, `.apk`,
  `.xcarchive`, `.msi`, `.msix`, `.deb`, `.rpm`, `.AppImage` or `.exe`, a signed `.app`, a
  `.dSYM`, or a `.zip` with a version in its name, at any depth. A rebuild makes another
  one, not the signed copy that shipped. Debug builds, Gradle's intermediate files and
  folders of downloads (`node_modules`, `Pods`, Swift `checkouts`…) don't count. A folder
  that can't be read whole is kept. It holds a build folder, a worktree's build folder, and
  a worktree that would go whole: `git worktree remove` deletes its build folders for good.
- **A file no build makes** (`local_files.rs`) is a `.env`, a signing key, or a name from
  `local_files`. A worktree that goes whole has them copied out; a folder that goes alone to
  the Trash would take them along, so moving them out is left to the person.
- **A recheck reads the sources again**, and the command that removes is built from that
  fresh look, never from the saved scan: a project that started to need a version after the
  scan keeps it.

### Processes

`src/procs.rs`: six kinds, action stop. A resource is a running process with what it
started, keyed by its pid and start time. Not a "memory cleaner": this only finds programs
nobody is using, and stops one only after `min_process_hours` (24) with none of its checks'
holdings. **Stopping** sends SIGTERM, then to what is left of what it started; simulators go
with `simctl shutdown`. `sparekit stop` and the MCP's `stop` ask the user the way `remove`
does, and the log gets the program's name only.

#### Agent sessions and their memory

A scan lists every agent session that is running, with the memory it and everything it
started take, and the largest things it started that still run. A session is never a
forgotten process. One case may be stopped, and nothing wider:

#### Stopping a quiet session of the Claude app

Approved by the owner on 2026-12-17: a person may stop a **quiet** session of the Claude app.
All of this has to hold, at the scan and again right before the stop:

- its own record (`<config>/sessions/<pid>.json`) says `idle`, and has for
  `session_quiet_hours` (24); the record is of this process, by its start time. Any other
  status, one sparekit doesn't know included, counts as working;
- nothing it was asked to run is still running, and nothing under it is of a role that
  can't be told: each process under it is its own (an MCP server by name, Claude Code's
  own `git`), asked for (a command of its shell tool, a dev server), or unknown, and only
  its own ones let it go. When a process started helps tell it, never proves its role
  (the owner, 2026-12-20, in place of the three-minute rule). It and what it started use
  under 2% CPU;
- it can come back: its conversation is on disk, and it is an open session of the Claude
  app. One opened in a terminal or an editor is closed there;
- sparekit doesn't run under it, and its folder isn't in `keep`.

How it goes is part of the rule. **The approval covers every process the stop ends**, each
by its pid, start time and role; right before the stop all of it is looked at again, and a
process added, gone or replaced needs a new approval. **Only the app or the page stops a session**, through the
system's dialog: `sparekit stop` and the MCP server refuse its id, so no agent can end
another's session, or its own. None is ticked to begin with, and the group has no box that
ticks them all. It is asked to end (SIGTERM), never killed. What is lost is said before:
timers and watches it set, and remote control until it is opened again.

That a session stopped this way goes on with its whole conversation was checked with Claude
Code 2.1.325 and a local stand-in for the API: after SIGTERM while idle, `--resume` kept the
session's id and sent every earlier message.

Other agents' sessions are shown and no more. Codex and Antigravity serve all their
conversations from one process, and neither they nor the command-line agents keep a record
sparekit can read of when a session last worked.

## Checks that apply to every resource

These checks apply to every resource, and no kind can refuse them
([model.md](model.md#4-check)). Removing or weakening one needs the owner's word
([model.md](model.md#8-rules)), and a test fails when one changes.

- **A kind the user turned off** (use: the user keeps it): a resource of that kind, and any
  resource whose action would reach one, is kept. When what an action reaches can't be
  told (a source inside it couldn't be read), that is an unknown holding.
- **A file open in it** (use): one look at the machine's open files per scan, a fresh one per
  recheck (safety rule 11).
- **On the user's `keep` list** (use): places, not spelling (safety rule 12). Nothing in
  `keep` is offered, whatever else says.
- **What programs' records say** (use, or unknown): see below.
- **Whether the action can be done here** (review): a resource on another disk than the
  Trash, where it couldn't be moved, or a method this system can't carry out
  ([systems.md](systems.md)).
- **Whether it frees enough** (review): removing it frees nothing, or under 5% of its size
  and less than the size floor.

### What programs' records say

Each holder reads its program's records into states ("a session idle since 26 hours,
working in folder X"). This check reads every holder's states and says what each state
holds, once for every program, so no holder can leave one out:

- an open conversation, thread or chat holds the folder it works in, however old it is;
- a running session holds itself and what it was asked to run; a process under it whose
  role its holder can't tell is an unknown holding;
- records that are there and can't be read are an unknown holding on everything they could
  name;
- archiving ends that session's holding and nothing else: a worktree worked in since is
  kept by recent use;
- **more than one session on a worktree**: every open session that names it counts. The one
  that worked last says how quiet the worktree is, for its build folders too, and one whose
  time can't be read counts as the last.

**Claims** are records in sparekit's own format, for a program sparekit has no holder for
(a private agent, a nightly script, a company's own tool): a small file in `claims/` that
names the folders it uses. A claim can only keep. Its format and every rule of it are in
[providers.md](providers.md#a-claim).

## Holders and their records

A holder is what sparekit knows of one program: how to tell its processes, where it makes
what it makes, and, if it keeps records of what it uses, how to read them. It finds no
holding: it reads records into states, and the [check on programs'
records](#what-programs-records-say) says what each state holds
([model.md](model.md#6-holder)). Each is a file in `holders/`. Where a program makes things
lets providers find those resources and say whose they are. The records below are private data of other programs, not published interfaces:
sparekit reads each only in the form it was written against, and any other form is records
that couldn't be read.

Each holder documents itself above its declaration in `holders/`
([adding.md](adding.md#documenting-a-module)): its program and how its processes are told,
its records and the versions it knows, what reads as unreadable, and its tests.

### Claude Code

`holders/claude.rs`, `CODE`: its running sessions and their state; its worktrees and each
session's scratch folder.

### The Claude app

`holders/claude.rs`, `DESKTOP`: another program than Claude Code, so a holder of its own. Its
registry of the worktrees its sessions lease, read only at the schema version it was
written against; any other keeps every worktree (safety rule 10).

### Codex

`holders/codex.rs`: its threads, read-only from its SQLite database.

### Antigravity

`holders/antigravity.rs`: the conversation lists of its app, its `agy` command and its
editor, each that exists.

### Cursor

`holders/cursor.rs`: called Grok Build since 2026-11-30; its chats and the worktree each
works in.

### What sparekit knows of each

| | running sessions | conversations that hold a worktree | stopping a quiet session |
|---|---|---|---|
| Claude Code, the Claude app | yes, with their state | yes | a person, in the app |
| Codex | yes | yes | no record says it is quiet |
| Antigravity, `agy` | yes | yes | no record says it is quiet |
| Antigravity's editor | yes | no list of its own: recent use | no |
| Cursor | `cursor-agent` only | yes | no |
| Gemini CLI, Aider, opencode, Amp, Copilot CLI | yes, by program | recent use | no |

Programs with no records sparekit reads (Gemini CLI, Windsurf, a terminal) keep a folder
only while they have a process in it, through the check for a process inside. Those
sparekit must tell by their processes (the last row) still have a holder, with no records
to read.

### Who works in a folder

Two agents often share one checkout, and one of them finishing says nothing about the
other. Every worktree, and every build folder by its checkout, lists its use holdings by
whose they are: each process whose working folder is inside it, named by the nearest agent
or app above it in the process tree (Cursor, Claude Code, Codex, Terminal…), each Claude app
session that leases it, and each open Codex thread, Antigravity conversation or Cursor chat
in it. Each is working (a process is there now), open (a session record active today),
quiet (an open record, no process, not active today) or finished (archived). When one agent
is quiet or finished and another is at work, the page and `explain` say so in one line.

The list explains; it decides nothing. Any process in a checkout keeps its build folders,
whoever's it is.

### Where knowing a program frees something

A holder finds no holding, so it can't take one away. In two places a rule that uses the
states holders read lets something go that otherwise would stay, and each is a check's rule,
not a holder's:

1. a worktree a session holds counts its quiet days from git's reflog, not from the dates of
   its files;
2. a shell that an agent started and left is a process that can be asked to end.

Another needs the owner's word, like any change that offers more for removal
([model.md](model.md#8-rules)).

## The core

The core asks every check that applies to a resource, counts a check that didn't answer as
an unknown holding, and gives one of the four answers ([model.md](model.md#5-holding)): use
and value over unknown, unknown over review, so an answer never understates
([model.md](model.md#7-core)). It holds the closed lists: the actions, the methods
([providers.md](providers.md#actions-and-methods)) and the kinds a policy may name
([policy.md](policy.md#what-a-policy-may-allow)). A report that names another method isn't
read. Adding to any list needs the owner's word.

An approval is a person's yes to exactly what they were shown, or a policy installed
beforehand ([policy.md](policy.md)). A policy only narrows, and never acts on a kind that is
off.

### Removal

1. The ids come from the last scan (safety rule 1). The core takes the lock.
2. It finds each resource again through its provider: the same key, the same fingerprint,
   every check asked again, and the approval (the token the person approved, or the policy) matched
   against what is there now (safety rule 2).
3. It writes the intent to the log and syncs it (safety rule 6).
4. It carries out the kind's method, one resource at a time.
5. It writes the result, the receipt and what was freed, as measured.

A removal or a stop refuses a resource of a kind turned off since the scan.

### The receipt

"Your work is kept" and "it came back" are checked, not promised. Right after a removal
sparekit looks, and writes the result of each check to the log with the removal:

- a worktree: the folder is gone, its last commit is still in the repo, its branch still
  points at it, and the copy holds every git-ignored file that was copied out;
- build output: the folder is gone, and `git status` of its checkout is the same before and
  after, entry for entry.

Right after a restore: the worktree is there, at the commit it had (if its branch moved on
since, the check fails and says where it is now), on its branch, and every copied file is
back with the size it had; what went to the Trash is where it was. A check that fails is
reported as failed; it never turns a result into a success. `sparekit receipt` lists every
removal with its measured free space, its checks and whether it came back.

### Measuring

A size says how big a resource looks, not what removing it gives back. pnpm's hard links and
APFS clones share their blocks with other files, so a folder of gigabytes can free almost
nothing. For everything that can be removed, the scan also works out **frees at least**:

- a file counts only its private blocks, as the file system reports them
  (`ATTR_CMNEXT_PRIVATESIZE`): those no other file shares;
- a hard-linked file counts only when all its names are inside the resource.

It is a lower bound. Blocks shared only among the files being removed are freed too, but
can't be told apart, so they aren't promised. Lower bounds can be added up, unlike sizes:
the total on the page and in the menu bar is their sum, with the size beside it. A resource
that couldn't be measured adds nothing to that total. What a stop may give back is said
before, as the memory the process takes: at most that, since shared pages count in every
process that shares them.

Two things delay the space:

- **The Trash** holds it until it is emptied. The page shows it on the disk bar and says how
  much there is and how much of it sparekit moved there. Without full disk access macOS
  hides the rest of the Trash; the page says that only this is counted, and doesn't ask for
  that access. sparekit never empties the Trash.
- **Time Machine's local snapshots** hold it until macOS deletes them. The scan counts them
  and says so.

Freed space is measured over the whole volume (safety rule 6).

### Restore

`sparekit restore` reads the log. Nothing is overwritten: if anything is at the original
path, it refuses.

- The line written before a move to the Trash names where each part goes. When sparekit is
  cut off before the result, what did move is listed and can be put back.
- `git worktree remove` can delete the folder and then fail on its own record of the
  worktree. An error from it is therefore not word that the files are still there. sparekit
  looks: a folder that is gone is a removal, logged as one with what git said, and `restore`
  adds the worktree again over git's leftover record. If the folder is there, the copy of
  its ignored files is dropped only when every file of it is still in place, byte for byte;
  otherwise it stays, and the result says where.
- Every line of the log carries a version. A log that is there and can't be read is an
  error, not an empty log, and so is one with lines of a newer sparekit.
- The log says how many ignored files were copied out. When the copy is gone or holds fewer,
  the list says the worktree can come back in part, and restoring it reports
  `restored-partly` with what is missing, never `restored`.

| Removed | Comes back | How |
|---|---|---|
| `worktree` | its checked-out files and the copied-out ignored files; not its build folders | `git worktree add <path> <branch>`; detached at its last commit if the branch is gone |
| Trash: `android-avd`, `android-image`, `build-dir`, `worktree-build`, `xcode-derived`, `xcode-device-support`, `ai-model`, `android-ndk`, `playwright-browser`, `agent-temp`, and the other versions moved there | as it was | moved back from the Trash, while it is still there |
| `sim-device`, `sim-runtime` | no | `simctl delete` is final: Xcode makes a simulator or downloads a runtime again |
| `rust-toolchain` | no | `rustup toolchain install` downloads it again |

### A machine with no trash

Approved by the owner on 2026-12-19: where the system has no trash folder, what would go to
the Trash goes to sparekit's own trash, the folder `held`, and is deleted after `hold_days`
(30). It is the one place sparekit deletes for good something that was the user's. Every
rule of it is in [systems.md](systems.md#a-machine-with-no-trash).

### Scanning

Almost all of a scan is system time spent walking trees. Three things keep it short:

- **One call for many files** (`list.rs`): `getattrlistbulk` gives the name, size, age, links
  and unshared bytes of a folder's files together. When it doesn't answer for every entry,
  the folder is read the slow way, with the same answers; a test compares the two.
- **What stays keeps its size for 6 hours**, as long as nobody used it since. Its size
  decides nothing. What can go is measured in every scan, and every check that decides
  whether something can go runs in every scan. A resource's details say when an older size
  was measured.
- Worktrees, repos and build folders are checked several at a time.

On the test Mac (538 resources) that is a minute or two for the first scan and under a
minute after it.

## The user's rules

Decided by the owner on 2026-12-16: every rule sparekit decides by is visible, and the
developer can change it. `settings.json` in the state folder holds what they changed:

| Key | Default | What it sets |
|---|---|---|
| `recent_days` | 7 | how long a worktree no program's records cover, or a scratch folder, is kept after its last change |
| `device_days` | 7 | how long a simulator, its runtime or an emulator is kept after its last use |
| `tool_days` | 7 | the same for DerivedData, device support and versions of tools |
| `worktree_build_days` | 7 | how long a kept worktree must be quiet before its build folders are offered |
| `build_stale_days` | 30 | how long a repo must be untouched before its build folders are offered |
| `model_idle_days` | 30 | how long a downloaded model is kept after it was downloaded or last known to be read |
| `min_process_hours` | 24 | how long a forgotten process must have run |
| `session_quiet_hours` | 24 | how long an agent session must be quiet before a person can stop it |
| `save_limit_mb` | 100 | how much of a worktree's local files is copied out before it goes |
| `min_build_mb` | 20 | build folders, models and scratch folders under this aren't listed |
| `hold_days` | 30 | on a machine with no trash: how long a removed resource waits before it is deleted (never under 1) |
| `dialog_on_x11` | true | Linux: ask in a dialog on an X11 screen too. `false`: under Wayland only, where no other program can press the button |
| `keep` | none | paths that are never offered, whatever else says |
| `local_files` | none | more names (`*.sqlite`) of files in build folders that are copied out |
| `roots` | none | the folders to scan when none is named |
| `skip` | none | parts of the scan to leave out: `devices`, `caches`, `ai`, `processes` |
| `skip_kinds` | none | kinds turned off, by their ids ([providers.md](providers.md#turning-a-kind-off-skip_kinds)) |

Three limits:

1. **Only a person changes them.** The file is edited by hand, or on the page: Rules →
   Advanced, off until it is ticked (asked for by the owner on 2026-12-17). The page has the
   thresholds, from 1 to 3650; the rest, and a 0, are for the file. A change that keeps more
   than now is saved at once. One that offers more than now, compared with the value it has
   and not with the default, is saved only after a yes in a dialog of the system, like a
   removal, because a program that could lower a rule by itself would be halfway to
   confirming for the user. Each change is a line in the log (`rules-changed`), written
   before the settings, and the rest of the file is kept.
   The MCP server has no tool that writes it; its `scan` arguments and the CLI's flags can
   ask for more caution than the file, never for less. An agent that could lower a rule and
   then ask for the removal would be confirming for the user (safety rule 7). An agent with
   shell access can still edit a file: sparekit isn't a sandbox, and says so.
2. **Three checks have no switch** (see the end of the safety rules).
3. **Every change stays visible.** Each scan carries every threshold with its value, default
   and whether the user changed it; a change that offers more than the default is marked as
   such. The page lists them under "The rules, and what you changed", the CLI in
   `sparekit rules` and at the end of `scan`.

A settings file that is there and can't be read (bad JSON, an unknown key, a relative path,
a kind no provider has) changes nothing and stops every removal: its rules may have been
stricter than the defaults.

`recent_days` once decided for devices and tools too. A file that raised it and doesn't name
the other two keeps all three raised; one that lowered it lowers only its own. Moving it on
the page writes the other two down as they are.

Not yet settable: which folder names count as build output.

## The ways in

Three interfaces over the one core: the desktop app, the CLI with its page, and the MCP
server. What each shows, how each asks, the page's screens and states, the dialog, and
the report they all read are in [interface.md](interface.md).

## Open questions

- Default scan roots: `~/Developer`, `~/Projects`, `~/code` and `~/src`, if they exist. Is
  that right, or only what the user passes?
- Cursor: a chat that really ran in a worktree hasn't been seen yet.
- Freed space is measured over the whole volume, so anything else writing at the same moment
  skews it, and APFS can release blocks a little later.
- Simulators: Xcode recreates its default simulators on some updates. Should empty ones (no
  apps, never booted) be grouped so they don't crowd the list?
- **Starting from what is needed.** sparekit lists what may go. It could start from what
  the machine needs: how much space the disk lacks, or whether the memory is under pressure
  (macOS's memory pressure; on Linux, PSI where the kernel has it). Then it would say how
  much is still missing, and offer nothing more once that is reached.
- **Freed now and freed later.** Moving to the Trash on the same disk frees nothing until
  the Trash is emptied. The result says so; the main number could too, by showing what
  frees space now apart from what frees it later.
- **A stop's result after the machine settles.** Whether the processes ended, and how the
  memory pressure changed, rather than the memory they took before.
- **The scan's own cost.** One look at the machine shared by every provider, cheap
  measures apart from costly checks, and the scan's time, disk reads and peak memory
  measured on a fixed set of projects. The safety checks are made again before every
  action whatever is shared.
