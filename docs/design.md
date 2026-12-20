# Design

What sparekit is, by the model in [model.md](model.md): the rules every part keeps, each
provider and its kinds, the checks that apply to every resource, the holders, the core, and
the ways in. The seven words (resource, kind, provider, check, holding, holder, core) are
defined there and used here with that one meaning. This page describes the system as the
model says it is to be; where the code doesn't match yet is listed once, in
[model.md](model.md#where-the-code-doesnt-match-yet).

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
  to. Its window *is* the live page (`page.html`), so there is one interface.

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
resource](#checks-that-apply-to-every-resource).

In the tables below, "Found by" says which check: a check in the provider, a check the kind
chooses, or a check on every resource.

The two checks many kinds choose today:

- **Recent use**: a set of paths, and a number of days from the settings. A date that can't
  be told is an unknown holding.
- **A process inside**: a process works in it or runs from it. Processes that can't be
  listed are an unknown holding on every resource that chose this check.

Each resource carries its reasons, costs and how it comes back as structured facts (`code`
and values), so the CLI words them in English and the page in any language.

### Worktrees

One kind, `worktree`, action worktree.

**Found from** `git worktree list --porcelain` of every repo under the scan roots, and the
folders where holders say their programs make worktrees: `<repo>/.claude/worktrees/*`,
`~/.cursor/worktrees`, `~/.codex/worktrees`, `~/.gemini/antigravity/worktrees`. The holder
that says where also says whose the worktree is.

**Facts shown, not holdings**: size (allocated blocks; hard-linked and cloned blocks are
counted in every place that has them), what removing frees at least ("Measuring"), the
branch, and whether it is merged (`git rev-list --count <default>..HEAD` is 0; squash merges
are caught with `git cherry`).

| Holding | Type | Found by |
|---|---|---|
| uncommitted changes (`git status --porcelain` is not empty) | value | a check in the provider |
| ignored files that aren't build output, over `save_limit_mb` (100 MB) together | value | a check in the provider |
| a finished package in one of its build folders (see `build-dir`) | value | a check in the provider |
| git can't list its ignored files, or a build folder in it can't be read | unknown | a check in the provider |
| locked (`git worktree list` says `locked`) | review | a check in the provider |
| a process inside | use | a chosen check |
| recent use, when no program's records cover it: touched within `recent_days` (7) | use | a chosen check |
| an open conversation, a running session or a lease that names it | use | every resource: programs' records |

"Touched" for recent use is the newest of the worktree's folder, its index, its HEAD and its
HEAD reflog. A worktree a session holds counts its quiet days from git's reflog, not from the
dates of its files.

**Removed by** the method `worktree`, the core's transaction: copy out the ignored files git
doesn't keep, write the intent to the log, `git worktree remove` without `--force`, then look
at what happened ("Restore").

**Comes back**: its checked-out files and the copied-out ignored files, not its build
folders: `git worktree add <path> <branch>`, detached at its last commit if the branch is
gone.

### Worktree builds: the build folders inside a worktree

One kind, `worktree-build`, action trash. A worktree that has to stay often holds tens of
gigabytes of `target` and `node_modules`. Those can go without it, and `restore` brings them
back from the Trash. Every holding below is checked at the scan and again right before the
removal:

| Holding | Type | Found by |
|---|---|---|
| it isn't plainly build output: not a known build name, git doesn't ignore it, git tracks something in it, it is a symlink, or a git repo sits anywhere inside it | value | a check in the provider |
| what that needs can't be read | unknown | a check in the provider |
| a finished package, or a file a build doesn't make, in it | value | a check in the provider |
| the worktree is locked in git | review | a check in the provider |
| a process inside the worktree, or an agent session running in it | use | a chosen check, and every resource: programs' records |
| recent use: someone worked there within `worktree_build_days` (7) | use | a chosen check |

- **The one repo allowed inside** (approved by the owner on 2026-12-15) is a Swift package
  its package manager downloaded: in a `checkouts` folder, with a remote, no changed or
  untracked file, no stash, and no commit its remote and tags don't have, the reflog
  included. If any of that can't be read, the folder is kept.
- **Recent use** is the newest of: the worktree's folder, its HEAD, the last entry in its
  HEAD reflog, every changed, untracked or ignored file that isn't build output, the build
  folder's own upper levels, and the last activity of the session that holds it. If one of
  them can't be told, the folder is kept. The date of the index isn't proof of work: an app
  running `git status` rewrites it (on the test Mac, in 11 idle worktrees on the same day).
  It still counts, as in recent use of a worktree, for a worktree no program's records cover.
  No flag and no agent tool lowers the 7 days; only the user's own settings file does, and
  the scan then says so.
- **Not holdings here**: uncommitted changes and an open, quiet session (safety rule 4).
  Neither is touched, and the session builds or installs again. Both are named on the
  resource, so the person deciding sees them.
- The build folders of a worktree that can go whole aren't listed, as they go with it. They
  are left out only after the core has decided, so leaving a row out never drops a
  holding: a build folder of a kind that is off keeps its worktree, which says why. The
  totals count a listed folder once, as itself and not again in its worktree. Taking a
  folder out leaves its parent's date as it was, so it doesn't pass for work on the worktree.

### Caches

Fourteen kinds, found from the scan roots, Xcode's folders, the tools' own folders and the
repos that name versions.

| Kind | Action | Kept when (holdings) | Comes back |
|---|---|---|---|
| `build-dir`: a build folder (`node_modules`, `target`, `.build`, `.venv`, `Pods`…) in a repo under the scan roots | trash | use: the repo was worked on within `build_stale_days` (30) (its index, HEAD, HEAD reflog or the folder's upper levels), or a process inside the repo or a file in the folder open. Value: git doesn't ignore the folder, git tracks a file in it, or it holds a git repo, a file no build makes, or a finished package | the next install or build |
| `xcode-derived`: Xcode DerivedData, per project | trash | use: a process inside, or built or opened within `tool_days` (7) | the next Xcode build (a full build and re-index) |
| `xcode-device-support`: per OS version | trash | use: copied within `tool_days` (7). Value: it is the newest of its platform | Xcode copies it again from the device |
| `cache`: tools' caches (Homebrew, npm, pnpm, Yarn, CocoaPods, pip, uv, Go modules and builds, Gradle, Cargo, Maven, Bun, SwiftPM, JetBrains, Cypress, Puppeteer, Bazel, Hugging Face datasets, and the simulators Xcode keeps for previews and tests) | show | always: listed from the size floor up, each with its tool's own clean command when it has one | the next install or build |

- **Only main checkouts are walked** (a folder with a `.git` directory), up to 4 folders
  deep, never into a nested repo or worktree; worktrees are the worktrees provider's.
- **Build folders of repos worked on lately are listed as kept**, with their size, so the
  largest folders aren't hidden.
- **Build folders under `min_build_mb` (20 MB) aren't listed.**
- **A finished package** is a `.dmg`, `.pkg`, `.ipa`, `.aab`, `.apk`, `.xcarchive`, `.msi`,
  `.msix`, `.deb`, `.rpm`, `.AppImage` or `.exe`, a signed `.app`, a `.dSYM`, or a `.zip`
  with a version in its name, at any depth. A rebuild makes another one, not the signed copy
  that shipped. The resource names up to three, and moving them out frees the folder. Debug
  builds and Gradle's intermediate files don't count, nor does anything in a folder of
  downloads (`node_modules`, `Pods`, Swift `checkouts`…). A folder that can't be read whole
  is kept. The same holds for the build folders inside worktrees, and for a worktree that
  would go whole: `git worktree remove` deletes its build folders for good. DerivedData
  isn't checked: Xcode puts archives elsewhere.
- **A file no build makes** is a `.env`, a signing key, or a name from `local_files`. A
  worktree that goes whole has them copied out; a folder that goes alone to the Trash would
  take them along, so moving them out is left to the person.
- **Nothing is offered when removing it frees nothing**, or under 5% of its size and less
  than the size floor: the rest is shared with files that stay. Nor when it is on another
  disk than the Trash, where it couldn't be moved. Both are review holdings, found by checks
  on every resource ([below](#checks-that-apply-to-every-resource)).
- **Package caches are only shown**: each tool's own clean command knows what is in use, and
  sparekit can't.

DerivedData is named from `WorkspacePath` in its `info.plist`: "for X", "for X, which is no
longer there", or "shared by every project".

The versions of tools, and what is only shown. Each of the first eight also chooses recent
use: installed or used within `tool_days` (7). "Newest" is a value holding: the newest
version of each stays.

| Kind | Action | Kept when (holdings) | Comes back |
|---|---|---|---|
| `android-ndk`: `<sdk>/ndk/<version>` | trash | a Gradle file of a repo under the scan roots names the version; a repo builds native code without naming one; newest | SDK Manager, or `sdkmanager "ndk;<version>"` |
| `playwright-browser` | trash | an install listed in Playwright's own `.links` folder asks for that build in its `browsers.json`; there are no links, or one can't be read | `npx playwright install` |
| `rust-toolchain` | vendor (`rustup toolchain uninstall`) | it is rustup's default, a folder override, or named by a repo's `rust-toolchain` file; no default is set | `rustup toolchain install` |
| `gradle-dist`: `~/.gradle/wrapper/dists` | trash | a repo's `gradle-wrapper.properties` names it; newest | the wrapper downloads it |
| `android-sdk-part`: `platforms` | trash | a repo's Gradle files name its API level; an Android project's level can't be read; newest | the next Android build that needs it, or `sdkmanager` |
| `android-sdk-part`: `build-tools` | trash | a repo names the version or builds with its API level; an Android project names no version, so its Gradle plugin picks one; newest | the same |
| `node-version`: nvm, fnm | trash | `.nvmrc`, `.node-version`, `.tool-versions`, `mise.toml` or Volta's pin in a repo matches it; the manager's default, or the default can't be read; a repo asks for an alias such as `lts/*`; npm packages are installed globally in it; newest | the manager's install command |
| `claude-version`: Claude Code's versions | trash | the `claude` link points at it, or there is no link; a process has it open; newest | `claude install <version>` |
| `python-version`: pyenv | show | always: a virtual environment anywhere may be built on it | – |
| `ios-backup`: iPhone and iPad backups | show | always: it may be the only copy | nothing |
| `xcode-archive` | show | always | nothing: its dSYMs are the only way to read a shipped build's crash reports |

A recheck reads the repos again, so a project that started to need a version after the scan
keeps it. Toolchains that are links to someone's own build aren't listed.

### Devices: simulators, emulators and VMs

Five kinds. These are the largest resources that general cleaners only flag.

| Kind | Found from | Kept when (holdings) | Removed with | Loses |
|---|---|---|---|---|
| `sim-device`: iOS simulator | `xcrun simctl list devices -j` | running, or used within `device_days` (7) | `xcrun simctl delete <udid>` | nothing of yours. One with apps, or pictures beyond the samples, is left for the user to decide: deleting it is final |
| `sim-runtime`: simulator runtime | `xcrun simctl runtime list -j` | a simulator on it runs or has apps; used within `device_days`; simctl says it isn't deletable | `xcrun simctl runtime delete <id>` | nothing of yours: a download. Empty simulators on it stop working until it is back |
| `android-avd`: Android emulator | `~/.android/avd/*.ini` and `*.avd`, when the folder has an emulator's `config.ini` (an `.ini` can point anywhere) | running (its `-avd` command line, or the pid in its lock file); used within `device_days` | moved to the Trash with its `.ini` | its apps, their data, snapshots |
| `android-image`: Android system image | `<sdk>/system-images/*/*/*` with a package file | an emulator boots from it | moved to the Trash | nothing of yours: a download |
| `vm` | the tool's disk folder (Colima, Lima, Docker Desktop, OrbStack, Podman); for Parallels and UTM each `*.pvm`, `*.macvm` or `*.utm` in their default folder | always: shown only | never | every image, container and volume; for Parallels and UTM the whole computer |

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
- **The command that removes is built from the fresh look** of the recheck, never from the
  saved scan.

### AI models and agents' data

| Kind | Action | Kept when (holdings) |
|---|---|---|
| `ai-model`: a model in the Hugging Face hub, LM Studio or Whisper's folder | trash | use: a file of it open (a check on every resource), or a file in it read or written within `model_idle_days` (30). A model in LM Studio's folder is only shown: nothing there tells a download from a model the user converted or trained |
| `ai-data`: what holders say their programs keep (the conversations and data of Claude Code, the Claude app, Codex, Gemini, Cursor and AnythingLLM), and Ollama's models | show | always |

- **Hugging Face's shared files.** Newer versions keep big files once, in `hub/blobs`, and
  each model links to them. The files only this model links to go with it and count in its
  size; files another model links to stay. A layout marked with another version is kept whole.
- **Reads are recorded only roughly** by the system, so a recent one keeps a model, and an
  old one proves nothing. That is why models go to the Trash.
- **Ollama** shares files between models in its own format, so only `ollama rm` is safe there.

### Agents' scratch folders

One kind, `agent-temp`, action trash. Claude Code gives every session a scratch folder in
the folder its holder names (`claude-<uid>` under the system's temp folder), and nothing
clears them until a reboot. Each session's folder is one resource.

| Holding | Type | Found by |
|---|---|---|
| its session is running, or is open in the Claude app even with no process, when the folder's name is the session's id | use | every resource: programs' records |
| a record of sessions can't be read | unknown | every resource: programs' records |
| a process inside, or a file in it open | use | a chosen check; every resource: open files |
| a change anywhere in it within `recent_days` (7); every file is looked at | use | a chosen check |
| a file in it can't be read for its date | unknown | a chosen check |

Most of the space is in folders named by a number sparekit can't tie to a session. Those go
by the last change alone, and the resource says so. What a scratch folder holds may be the
user's (a draft, a download), so removing it is never shown as "nothing of yours". It comes
back with `restore` until the Trash is emptied.

### Processes

Six kinds, action stop: a resource is a running process with what it started, keyed by its
pid and start time. Not a "memory cleaner": macOS manages memory well by itself. This only
finds programs that nobody is using.

| Kind | Found by |
|---|---|
| `proc-emulator`: Android emulator | a `qemu-system-*` process with `-avd` |
| `proc-simulator`: iOS simulator | `xcrun simctl list devices booted` |
| `proc-dev`, `proc-mcp`, `proc-shell`: dev server, MCP server, an agent's shell | a known program whose starter has ended (its parent is launchd), that isn't one of launchd's own services and doesn't come from an app or the system |
| `proc-session`: an agent session | its holder's records, or its program's name, or the script when the program is `node` or `python` |

A process can be stopped only when it has run for `min_process_hours` (24), and has none of
these holdings:

- **simulators**: a window is open, or Xcode is building or testing;
- **emulators**: what started it still runs; it has a window (one started by Android Studio
  shows inside Studio's, so it counts as hidden only once Studio is gone); something other
  than `adb` is connected to it; it uses 10% CPU or more;
- **the others**: a terminal holds it, a process under it is an agent, it has an open
  connection (except between its own parts), or it uses 2% CPU or more with everything
  under it.

A single look can fall between two bursts of work, so the scan also keeps the processor time
used so far, and the recheck refuses when it moved more than an idle program's would (1
second and 0.5% of the time that passed; 10% for an emulator).

- **A server people also run for themselves and leave on** (`http.server`, `uvicorn`,
  `flask`, `rails`, `puma`, `serve`, `npm start`, `npm run preview`) is a review holding:
  shown and left to the user.
- **Gradle's and Kotlin's daemons aren't listed**: they always outlive what started them,
  and end by themselves.
- **An unknown program is never listed**: an orphan can also be someone's own server,
  started on purpose.
- **An agent's shell left behind is recognized only for Claude Code**, from its shell
  snapshots, which its holder reads. The others' look like any other `zsh -c`, so they
  aren't offered.
- **Stopping** sends SIGTERM to the process, waits, and then to what is left of the ones it
  had started. One that ignores it is reported as still running. Simulators go with
  `simctl shutdown`. `sparekit stop` and the MCP's `stop` ask the user the way `remove`
  does, and the log gets the program's name only.

#### Agent sessions and their memory

A scan lists every agent session that is running, with the memory it and everything it
started take, and the largest things it started that still run. A session is never a
forgotten process. One case may be stopped, and nothing wider:

#### Stopping a quiet session of the Claude app

Approved by the owner on 2026-12-17: a person may stop a **quiet** session of the Claude app.
All of this has to hold, at the scan and again right before the stop:

- its own record (`~/.claude/sessions/<pid>.json`) says `idle`, and has for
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
(a private agent, a nightly script, a company's own tool). It writes a small file into
`claims/` and takes it away when it is done:

```json
{ "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"] }
```

A claim can only keep: nothing in the file can say a folder is free, so nobody has to be
trusted to write one. Everything at, under or holding a claimed path stays. A claim file
that can't be read may name anything, so while one is there nothing with a place on disk
is offered. `until` (unix seconds) is optional: without it a claim holds until its file is
removed, and one whose time has passed is ignored.

## Holders and their records

A holder is what sparekit knows of one program: how to tell its processes, where it makes
what it makes, and, if it keeps records of what it uses, how to read them. It finds no
holding: it reads records into states, and the [check on programs'
records](#what-programs-records-say) says what each state holds
([model.md](model.md#6-holder)). Each is a file in `holders/`. Where a program makes things
lets providers find those resources and say whose they are. The records below are private data of other programs, not published interfaces:
sparekit reads each only in the form it was written against, and any other form is records
that couldn't be read.

### Claude Code

- **Its records**: `~/.claude/sessions/<pid>.json`, one for each running session: its pid
  and start time, its status (`idle` or working) and since when, the folder it works in, and
  `entrypoint` (`claude-desktop` when the Claude app opened it). Its conversations are in
  `~/.claude/projects/` (`<id>.jsonl`): a session whose conversation is there can come back.
- **What it makes**: worktrees in `<repo>/.claude/worktrees`; a scratch folder for each
  session in `claude-<uid>` under the system's temp folder; its data, `~/.claude/projects`.
- **Telling its processes**: the program `claude`, or `node` running
  `@anthropic-ai/claude-code`. A process under a session is its own (its `git`, run with
  `protocol.ext.allow=never`; an MCP server that started with it) or asked for (a shell its
  tool ran, known from its shell snapshots).

### The Claude app

Another program than Claude Code, so a holder of its own.

- **Its registry** of the worktrees it made, `~/Library/Application Support/Claude/git-worktrees.json`,
  read only at schema version 2. Each entry has `leasedBy: local_<session id>`. The
  session's own file, `claude-code-sessions/*/*/local_<id>.json`, says `isArchived`.
- **States it reads**: a worktree leased by a session, and a session open in the app. A
  worktree leased by a session that isn't archived is held, however old it is. One whose
  session is archived is judged by the other holdings, recent use among them. On the test
  Mac, 17 of 23 leased worktrees had not been touched for more than 7 days: recent use alone
  would have offered them.
- Another schema version, or a file it can't parse, is reported in the scan and keeps every
  worktree (safety rule 10).
- **What it makes**: `vm_bundles` in its data folder.

### Codex

- **Its records**: the newest `state_<n>.sqlite` in `~/.codex`, whose `threads` table gives
  each thread's `cwd`, `title`, `updated_at` and `archived`. Read only while those columns
  exist.
- It is read with the SQLite linked into sparekit, read-only. When that open fails it reads
  the file as it stands (`immutable=1`) only if the write-ahead log beside it is empty: the
  one open thread may be in the log and not yet in the file. Otherwise the list couldn't be
  read, and keeps every worktree, like a file it can't read at all.
- **What it makes**: worktrees in `~/.codex/worktrees`; its data, `~/.codex/sessions`.

### Antigravity

- **Its records**: the app, its `agy` command and its editor each may keep a
  `conversation_summaries.db` (`antigravity`, `antigravity-cli`, `antigravity-ide` under
  `~/.gemini`), with much the same conversations. Each list that exists is read. A
  conversation one list marks archived is archived only while no other list shows it later
  than that: one taken up again from the command is open. A time that can't be read may be
  later. Times are read with their zone.
- Its editor has been seen keeping no list of its own; where none is there, its worktrees go
  by recent use.
- **What it makes**: worktrees in `~/.gemini/antigravity/worktrees`; its data, `~/.gemini`.

### Cursor

Called Grok Build since 2026-11-30.

- **Its records**: `User/globalStorage/state.vscdb` in its data folder lists each chat in
  `composerHeaders` (with `isArchived`), and the chat's own data names its worktree
  (`gitWorktree.worktreePath`, or `reservedWorktree` once its changes were applied). A list
  that can't be read keeps every worktree. A Cursor that keeps chats without that list has
  chats sparekit can't place, which is a list that couldn't be read; one with no chat at
  all says nothing.
- The fields were read from the code of version 3.35.4 and its database, not yet from a chat
  that ran in a worktree.
- **What it makes**: worktrees in `~/.cursor/worktrees`. Its app works inside its own window,
  so only `cursor-agent` is seen as a running session.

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
([model.md](model.md#7-core)). It holds the closed list of actions, the closed list of
methods (`none`, `trash`, `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall`,
`terminate`, `simctl-shutdown`, `worktree`) and the closed list of kinds a policy may name.
A report that names another method isn't read. Adding to any list needs the owner's word.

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
| `skip_kinds` | none | kinds turned off, by their ids ([model.md](model.md#2-kind)) |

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

### The CLI and the MCP server

`sparekit scan`, `explain`, `remove`, `stop`, `restore`, `receipt`, `rules`, `held` and
`run-policy`; `--json` for programs. `--dry-run` shows what a removal would do and gives its
token. The MCP server (`sparekit-mcp`, stdio) offers `scan`, `explain`, `remove`, `stop` and
`restore`, and asks the person for every removal and stop (safety rule 7). Every scan through
it returns the link to the live page.

### The page

`page.html`, served by `sparekit serve`, by the MCP server's first scan, and by the app. It
shows the latest scan and rescans every 5 minutes.

- **Who may reach it.** It listens on 127.0.0.1 only, answers only `Host: 127.0.0.1` or
  `localhost` (no DNS rebinding), and a rescan needs a custom header that no other web page
  can send.
- **What can go** opens it: every candidate of every kind in one list, grouped by kind or by
  project, each with a tick. A group is one line until it is opened: its name, how many, how
  many of them are ticked, what removing costs and what it gives back. Ticked to begin with:
  only what goes to the Trash or downloads again and holds nothing of the user's. A
  worktree, a simulator, an emulator with its apps or an agent's scratch folder waits for the
  user's own tick. The one button names how many are ticked and what they give back, and
  sends exactly those ids; the question and its answer are still the system's dialog.
- **What stays, and why**: one line for each reason (`stays` on every resource), with how
  many, how large, and what would free them. When only recent use keeps something,
  `ready_in_days` says when it can go. The reason shown is the one that moves last: a build
  folder used yesterday that also holds a signed package is listed under the package, not
  under "used recently". A worktree's line counts its size without the build folders listed
  on their own.
- **By project**, a repo stands with its worktrees and its build output. A worktree's
  project is its repo. The project is always worked out, whichever grouping is open,
  because that is how shared work is protected.
- **Memory and processes, the history, the rules and the agent's commands** are screens of
  their own. What went and what stayed after a request shows where it was asked, with the
  way back.
- **How each kind is judged** (decided by the owner on 2026-12-17), on the Rules screen, for
  each type: where the last scan looked and what it couldn't check, then a row for each kind
  (when it is offered, how it goes, how it comes back, and its switch), then what always
  stays whatever the settings say. The numbers in the sentences are the settings as they are
  now. A test fails when a kind or a threshold has no words, and a debug build stops on a
  kind it doesn't know.
- **Languages.** The page builds every sentence from the scan's data, so a language is one
  dictionary. Ten today: English, Spanish, French, German, Portuguese, Russian, Chinese,
  Japanese, Arabic and Hebrew. The first time it opens in the browser's language. Each is one
  file, `src/lang/<code>.json`, with the words of the page, the menu and the dialogs, and a
  test fails when one lacks a text, a value or a list's line that English has. No native
  speaker has read the translations other than Hebrew yet. Arabic and Hebrew turn the page
  right-to-left, and paths and branch names stay left-to-right inside it.
- **Which agents are connected.** The page looks in the settings of Claude Code, Codex,
  Antigravity and Cursor for sparekit's MCP server, and offers the command only to one that
  lacks it. It reads those files and never writes them, and passes on nothing but a yes or a
  no.
- **Writing to us** (asked for by the owner on 2026-12-17). The page ends with two links,
  "Report a problem" and "Suggest a change", and the menu bar item has "Contact Support…".
  Each opens the user's own mail program on a message to `support@bdtech.app` with the
  subject `sparekit <version> — Support` (or `— Feedback`), the name first and in English in
  every language. sparekit sends nothing itself. The message starts with the version, the
  system's version and the surface, and nothing about the machine's files: no path, no
  resource, no log. The links are made by the core (`contact.rs`) and come to the page with
  its state; the app's window opens a link only when it is a mail to that address.

#### Removing from the page

Asked for by the owner: in the app's window on 2026-12-16, in any browser on 2026-12-17
(the core's `ask.rs` and `web.rs`). The page only asks: `POST /api/act` with a verb
(`remove`, `stop`, `restore`) and ids. The process that serves the page runs a fresh dry run,
opens a dialog *of the system* with what is left of the ids, what each one holds and what it
costs, and only the user's answer there calls `remove`, which checks each resource once more.
The page can't answer the dialog. Resources go one at a time, so quitting the app waits for
the one being removed and starts no other.

- **Who may ask.** Each run of the server makes a random key and writes it into the page it
  serves; a request must carry it in a header. Another web site can't read the page (no
  CORS), can't send the header (a preflight this server never grants), and can't reach the
  server under another name (the `Host` check); a request that names a foreign `Origin` is
  refused. Another program of the same user could read the key, and gets what the page gets:
  a dialog.
- **Who answers.** The app shows its own dialog, a window of its own
  (`sparekit-app/src/dialog.rs`), native and out of the page's reach: what happens comes
  first (deleted right away, worktrees, the Trash), what all of a group share is said once,
  a loss of the user's own is red, Return does nothing and Escape cancels. `sparekit serve`
  and the MCP server's page show an alert through `osascript`, with the words passed as
  arguments, never as script: Cancel is the default button, and an alert nobody answers in
  ten minutes is a no. It holds the first ten resources in full and counts the rest, which
  the page lists. Each says every loss in the page's own words for it, in the page's
  language.
- **Nobody to ask.** Over SSH, or where no dialog of the system can be shown, the page gets
  no key and shows the commands for the terminal and the agent instead of buttons.

#### Asking on Linux

Asked for by the owner on 2026-12-19: where an agent's client can't ask, and for the page
outside a terminal, Linux shows a dialog of `zenity`, whose button that removes is not the
default. Its rules, and the owner's choice on X11, are in
[linux.md](linux.md#asking-a-person).

### The disk and the memory

The disk and the memory on top of the page are live, read at every refresh (10 seconds), not
at the scan. It is information only: sparekit offers no button that "frees RAM". An amount
of memory is not a resource; a process is.

- **The bar of the RAM's parts**, split as Activity Monitor does: in use (wired, programs'
  own and compressed), and available (free, and cached files, which macOS gives up when
  asked). The pressure level is macOS's own. The wired part is the system's, its drivers and
  the graphics: stopping programs doesn't make it smaller.
- **The swap has a meter of its own**, under the RAM's, because it is on the disk: how much
  of the room set aside for it there is used. macOS grows that room as needed.
- **Each part opens the ten programs that take most of it** (`GET /api/memory`, with the
  page's header). A program is all its processes, an app's helpers counted as the app, by
  name only. It is read when a part is opened, not at every refresh: one `top` reads every
  user's processes.
- **What the system doesn't say per process is said, not guessed.** macOS gives no program's
  wired memory, and counts a program's compressed and swapped memory as one number, at its
  size before compression. What it takes of the RAM is estimated at the compressor's own
  ratio and marked ≈, its size before compression on hover. macOS writes many programs'
  compressed memory to the swap together, so the swap has no list. Linux gives swap and
  nothing of zswap. A program's RAM is its resident size, shared pages counted in each, as
  its footprint leaves out some of what is compressed.
- **Virtual machines running now** are named (`apple` for Apple's Virtualization, as Docker,
  OrbStack and UTM run; `parallels`; `qemu`, the Android emulator and others). Their memory
  is their process's own, not wired: macOS compresses an Apple VM's like any program's.
  sparekit shows them and doesn't stop them.

### The desktop app

**Status: approved by the owner on 2026-12-15; a first macOS version is built**
(`crates/sparekit-app`, built with `build-app.sh`). It can remove since 2026-12-16; it is
not released.

**The shell is Tauri 2.** The crate links `sparekit-core` and opens the page in the system's
own web view (WKWebView on macOS, WebView2 on Windows). No JavaScript build, no second UI.

| Option | For | Against |
|---|---|---|
| **Tauri 2** (chosen) | Rust, like the core; window, menu bar item, bundle, signing and a Windows installer in one tool; the same shell later on Windows | a large dependency tree in `Cargo.lock` |
| `wry` + `tao` directly | fewer crates | bundling, menu bar and installer by hand |
| Swift app around the CLI | smallest on macOS | a second language, and nothing of it carries to Windows |
| Electron | familiar | ships a browser to show one page |

The app crate stays out of the workspace's `default-members`, so `cargo build` and
`cargo test` for the CLI and the MCP server stay fast.

**The window.** The app calls the core's `web::start`, as `sparekit serve` does, and opens
the window on that `http://127.0.0.1:<port>/`. The page, its API and its protections
(loopback only, the `Host` check, the rescan header, the key) are the same ones. The page
gets no access to the app's native side: Tauri gives a page loaded from a URL no commands
unless they are granted, and none are. The window doesn't leave its own address; any other
link opens in the browser.

**Scans on a timer**: every 5 minutes while the window is open; every hour when only the
menu bar item is there; right away from "Scan now", and when the window opens on a scan
older than 5 minutes.

**The menu bar item.** Its title is the total that is safe to remove ("189 GB"). Its menu:
how many resources that is and when they were measured, Open sparekit, Scan now, Copy the
Claude Code command, Contact Support…, Quit. Nothing in it removes anything. It reads
`last-scan.json`, so a scan by the CLI or an agent updates it too. It speaks the system's
language, when it is one of the page's. Closing the window leaves the app in the menu bar,
without a Dock icon; Quit ends it.

**The MCP server.** Agents start an MCP server themselves, as a process they talk to over
stdio, so the app can't *be* that process. It ships it: `sparekit-mcp` and the `sparekit`
CLI sit inside the bundle, next to the app's own binary, at the same version as the core.

- The page's "connect" line shows the bundled server's real path, with a copy button:
  `claude mcp add --scope user sparekit -- /Applications/sparekit.app/Contents/MacOS/sparekit-mcp`.
  The app doesn't edit any agent's settings itself.
- **One page and one timer.** With the app running, the MCP server gives the app's link and
  starts nothing. The app writes its address to `page.json` in the state folder; the server
  checks that a sparekit page with the same state folder really answers there before using
  it, and otherwise starts its own page, on its own port, with its own 5-minute scans. It
  checks on every call, so quitting the app doesn't leave a dead link.
- Removal through the MCP asks as it always does (elicitation, or the system's dialog), and
  works with the app closed.

**What the first version leaves out:**

- Restoring from the window (the CLI and the MCP server do it), starting at login, automatic
  updates.
- A public release. The first build is for this machine, signed ad hoc. A release needs a
  Developer ID signature and notarization, which is a separate step. It can't go in the Mac
  App Store: the sandbox forbids `lsof`, `simctl` and reading other apps' folders.
- The menu bar item opens on a click, but not through the accessibility press action (seen
  with System Events), so VoiceOver may not open it. The same commands should also be in the
  app's own menu.
- macOS may ask once whether sparekit may read other apps' data (Docker's, OrbStack's and
  UTM's folders): it asks per app, and an app isn't covered by what the terminal was allowed.
- An app opened from Finder doesn't see the shell's variables, so a custom `ANDROID_HOME`
  isn't known to it; the default SDK folder is.

Windows is not part of this; what it needs is in [windows.md](windows.md).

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
