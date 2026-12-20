# The model: resources, holdings, holders and the core

*English · [עברית](he/model.md)*

**Status: written at the owner's request on 2026-12-20, as the definition to build on.** Where
the code doesn't match it yet is listed at the end. The safety rules in
[design.md](design.md#safety-rules--every-module-keeps-them) stand above it: nothing here
weakens one.

## In one paragraph

A **resource** is one thing that can be freed. A **holding** is any reason to keep it.
Holdings are declared in three places: by the resource's kind, by the **general holder**
for every resource, and by **holders**. A holder is a file that reads the records of
whatever uses resources, such as an agent, an app or a tool, and says which resources they
hold; its holdings apply to those resources only. The
**core** declares nothing: it gathers every holding, treats what couldn't be read as one,
lets a resource go only when it has none, and is the only part that removes.

## 1. Resource

**A resource is one thing that can be freed by one action, and has a key that names it for
good.**

| | Disk | Memory |
|---|---|---|
| What it is | a folder or a set of files, a worktree, a simulator, a runtime, a toolchain | a running process with what it started |
| Its key | a path, a UDID, a toolchain's name | the pid and the start time |
| Freed by | moving to the Trash, deleting by the tool that made it, removing a worktree | stopping it |
| What freeing gives back | the bytes on the disk, measured after | at most its resident memory and its swap, said before |

- **A process's memory is what it takes, not what stopping it frees.** Its resident size
  counts the pages it shares with other programs in each of them, and on macOS its
  compressed memory and its swap are counted together. So what stopping it gives back is at
  most that, and is said as "takes", never as a promise.
- **Its kind** says which action it may take and which holdings are checked on it.
- **Its fingerprint** is what must be unchanged between the scan and the removal.
- **Not a resource:** an amount of memory in the RAM; what takes room that no action frees
  (the RAM's wired part, the system's cached files, the images inside a VM); a program
  sparekit may not stop.

### Kind and provider

- **A kind is a declaration**: a family of resources under the same rules, with the action
  it may take and the holdings checked on it. `build-dir`, `sim-device`, `proc-dev`.
- **A resource provider is code**: it finds resources of the kinds it declares, checks on
  each the holdings its kind declares, and finds one again before it is removed. It
  decides nothing and removes nothing.
- **One provider can find several kinds of resources**, when they are found from the same
  source. The caches provider finds fourteen: build folders, DerivedData, tools' caches,
  toolchains and more. The devices provider finds simulators, emulators and VMs.
- **A new provider is written only for a new source**: when no provider asks the one that
  says the resource exists (git, `simctl`, the system's list of processes). A kind found
  from a source a provider already asks is a new kind in that provider.
- **Every provider has one format** (`Provider`: its kinds, the facts that answer each
  holding, its words, `discover` and `find`). How it finds is its own code.
- **A kind is the unit the user turns on and off**, not a provider: a provider stays one
  way of finding, and each kind it finds has a switch of its own.

### Turning a kind off

- **In the settings**, `skip_kinds` lists the kinds that are off, by their ids
  (`"skip_kinds": ["ios-backup"]`). An id no kind has is an error in the settings, which
  stops every removal until it is fixed, as any error in them does.
- **A kind that is off is not listed, not offered and not acted on.** Its provider may
  still find it in the same pass; the core drops it before the report. The report names
  the kinds that are off, so nothing is hidden without the page saying so.
- **Turning a kind off keeps more, and is saved at once. Turning one on offers more**, and
  is saved only after the person says yes in a dialog of the system, as a rule that offers
  more is. Either change is written to the log before the settings.
- **A removal or a stop refuses a resource of a kind turned off since the scan.**
- **On the page**, each kind's row under "how each kind is judged" has its switch.
- `skip`, which turns off whole parts of the scan (`devices`, `caches`, `ai`,
  `processes`), stays as it is.

## 2. Holding

**A holding is any reason to keep a resource.** Every holding is of one of four types,
because each one is shown and answered differently:

| Type | What it means | Examples | The answer it gives |
|---|---|---|---|
| **Use** | something uses it, now or lately | a file open in it, a running session working in it, a terminal holding a process, recent use | `protected` |
| **Value** | it holds something that would be lost | uncommitted changes, a finished package, a file no build makes | `protected` |
| **Unknown** | something needed to check it couldn't be read | a list that can't be read, processes that can't be listed | `missing` |
| **Review** | no reason to keep is known, but removing it isn't sparekit's call | a locked worktree, a cache its own tool cleans | `review` |

A resource with no holding of any type is a `candidate`. When it has several, the
strongest answer wins: use and value over unknown, unknown over review.

## 3. Who declares holdings

Three sources, and only these. Each one only adds holdings: none can take one away, and
none can say a resource is free.

### 3.1 The resource's kind

Each kind declares the holdings checked on resources of that kind, and its provider checks
them by signs the system shows to anyone: a terminal, a window, a parent that still runs,
an open connection, uncommitted changes, a package in a build folder. These are holdings
that only make sense for that kind.

### 3.2 The general holder

**The holdings that apply to every resource, always.** No kind can refuse them.

| Holding | Type | Applies to |
|---|---|---|
| A file open in it | use | every resource with a place on the disk |
| On the user's "always keep" list | use (the user holds it) | every resource |
| Named by a claim | use (the tool that wrote the claim holds it) | every resource with a place on the disk |

A change to the general holder is a change to safety: it needs the owner's word, and a test
fails when it changes. How much removing frees is not a holding: it is measured by the core
as part of removal.

### 3.3 Holders

**A holder is a file that teaches sparekit to read the records of whatever uses
resources — an agent, an app, a tool or a script — and says what those records hold.**
What makes something have a holder is not what it is but that it keeps records of what it
uses. There is one holder for each place such records are kept: Claude has two, Claude
Code and the Claude app, because each keeps its own records, in its own place and format.
Claude Code's records say which folder a conversation works in and which session is
running, idle or busy; the app's say which worktree it keeps.

- **A holder names what it holds**: a path, a pid. Its holdings apply to every resource it
  names. The resource doesn't choose whether to accept them.
- **A holder reports states; what a state shared by every holder means is the general
  holder's.** A holder says a conversation is open in a folder, or a session is idle
  since an hour. That an open conversation holds the folder it works in is one rule for
  every holder, so that no holder can leave it out.
- **A holder only adds.** A holder that says it holds nothing frees nothing, and a
  holder's records that can't be read are an `unknown` holding on everything they could
  name, never an empty list.
- **Records not found are not a program not running.** `Read::Absent` is only for
  records absent while nothing of the program they describe runs. When a process of it runs
  and its records aren't where the holder looks (it may keep them elsewhere, as Claude Code
  does under `CLAUDE_CONFIG_DIR`), they are records that couldn't be read: an `unknown`
  holding on everything they could name.
- **A holder describes records, never a running instance.** A session of Claude Code
  running now is a resource; its holder is how sparekit reads what that session holds.
- **A holder also says where what it describes keeps what it makes**: the folder it makes
  worktrees in, the folder its sessions make scratch folders in, where its data is. That
  isn't a holding. It lets providers find those resources and say whose they are.
- **There is a holder only for what no sign shows.** A terminal, an editor with a file
  open, Xcode building: the kind and the general holder find those. Something with no
  records sparekit reads has no holder, however much it uses: a terminal, Chrome.

Why holders are files of their own: what one set of records says reaches many kinds.
Claude's records matter to worktrees, scratch folders, agents' data and processes. Written
into each provider, every agent would be code in every provider, and one missed place a hole.
As a holder it is written once, and the core applies it to every resource it names.

## 4. The core

**The core enforces. It declares no holding and knows no kind and no program.** For every
resource it:

1. **gathers** the holdings of its kind, of the general holder, and of every holder that
   names it;
2. **treats what wasn't read as a holding** of type unknown: a check that couldn't be
   read, a check no one answered, and a check turned off. Every check the resource's kind
   and action ask starts as not read, and only an explicit answer changes that;
3. **decides**: the resource may go only when it has no holding of any type;
4. **removes**, and is the only part that does: it looks again through the provider (the
   same key, the same fingerprint, every holding gathered again), matches a person's
   approval against what is there now, carries out one method of the closed list, writes
   the log, and measures what was freed.

The core also holds the two closed lists, the actions and the methods that carry them out.
A kind chooses from them; adding to either needs the owner's word.

### Who checks each holding

| Holding declared by | Checked by |
|---|---|
| a kind, by a check only that kind needs (`git status` on a worktree, who is connected to an emulator, a package in a build folder) | the provider, in its own code |
| a kind, by a general check it chooses ("used in the last 7 days", "a process runs from it") | the core |
| the general holder (a file open in it, "always keep", a claim) | the core |
| a holder (a conversation open in a folder) | the holder reads the records it describes; the core applies what it found to every resource it names |

**Verifying catches an omission, not a mistake.** Every check starts as not read. When a
provider doesn't answer one, it stays not read and the resource is kept. When a provider answers wrongly
("no file open", having looked in the wrong folder), the core sees an answer that was read
and found nothing. So a check that applies to every resource, or to many kinds, is written
once and run by the core: one implementation, tested once. A provider checks only what its
kind alone needs, because only it knows how.

### General checks

**A general check is a check the core runs, that a kind chooses with its parameters.** The
kind declares, for example, "used in the last 7 days", and the core runs that check with one
implementation for every kind that chose it. A check that more than one kind needs becomes
a general check; a check only one kind needs stays in its provider. So the core knows
checks, never kinds.

## 5. Rules that follow from the model

- **Holdings only add.** No source can remove a holding found by another.
- **Holdings apply by what they name, not by the resource's choice.** A new kind gets the
  general holder's holdings and every holder's, without saying so.
- **What wasn't read holds.**
- **Only the core decides, and only the core removes.**
- **What applies to many is checked once, by the core.** A provider checks only what its
  kind alone needs.
- **A new holder whose holdings would let something be stopped or removed that wasn't
  before** needs the owner's word, as the general holder does.

## 6. An example: a kind under the model

An illustration, not code that exists: Xcode's DerivedData (`xcode-derived`) as it would be
declared by this model. Today it is one line in the caches provider,
`to_trash("xcode-derived", "Xcode DerivedData", &["use", "recent"])`, and its checks are
written in the provider's code.

```rust
Kind {
    // Who it is: the id is also its key in the switch (`skip_kinds`), the report and the page.
    id: "xcode-derived",
    name: "Xcode DerivedData",

    // Its action, from the core's closed list; the action says which methods are allowed.
    action: Action::Trash,

    // General checks: the kind only chooses them and sets their parameters. The core runs them.
    general: &[
        // Recent use: was any of these paths touched within `tool_days` (7 by default)?
        Check::Recent {
            days: Rule::ToolDays,
            paths: &[".", "info.plist", "Logs/Build", "Index.noindex", "Build/Products"],
        },
        // A process running from inside it, such as Xcode building.
        Check::ProcessInside,
    ],

    // Checks only this kind needs: the provider runs them, in its own code.
    own: &[],   // DerivedData has none.

    // What is lost and how it comes back: words, in all ten languages.
    loses: "derived_data",      // the project's build products, logs and index
    comes_back: "cb_derived",   // the next Xcode build (a full build and re-index)
}
```

**Not in the declaration, because it always applies:** the general holder (a file open in
it, "always keep", a claim), and every holder whose records name the folder.

**In the provider (`caches.rs`), because it is code, not a declaration:** `discover` walks
`~/Library/Developer/Xcode/DerivedData`, one resource for each folder in it, keyed by its
path and named from `WorkspacePath` in its `info.plist`; the facts shown that are not
holdings ("for project X", "for X, which is no longer there", "shared by every project");
and `find`, which finds it again before it is removed.

**A kind with checks of its own:** a build folder (`build-dir`) chooses the same general
checks, and adds in `own` a finished package in it (`.dmg`, `.ipa`, `.aab`) and a file no
build makes (`.env`, a signing key). Both are holdings of type value, and only its
provider knows how to check them.

The fields `general` and `own`, the type `Check`, and the split between the core's checks
and the provider's don't exist in the code yet.

## 7. An example: a holder under the model

An illustration, not code that exists: Claude Code's holder as this model would declare it.
It is the fullest holder: records of sessions, of conversations and of scratch folders,
with parts of what is known of it written in providers today (`procs.rs`, `discover.rs`),
which move to it here.

```rust
Holder {
    // Who it is. One place of records: the Claude app has a holder of its own.
    id: "claude",
    name: "Claude Code",

    // How to tell its processes. This is telling them apart, not holding.
    programs: &["claude"],
    packages: &["@anthropic-ai/claude-code"],

    // Where it keeps what it makes. Not a holding: providers use it to find those
    // resources and say whose they are.
    makes: Makes {
        worktrees: Some(".claude/worktrees"),       // written in discover.rs today
        scratch: Some(|| temp().join("claude-{uid}")),
        data: &[("Claude Code", ".claude/projects", "chats")],
    },

    // Its records, and how to read them. Each reader gives states, or "not read".
    records: &[
        Records { place: "~/.claude/sessions/<pid>.json", read: read_sessions },
        Records { place: "~/.claude/projects/", read: read_conversations },
    ],

    // How to tell a process of its own from one it was asked to run (from the proposal).
    child: Some(child),
}

/// One session for each file. States only: what they mean is the general holder's.
fn read_sessions(cfg: &Config) -> Read<Vec<State>> {
    // The folder is there and can't be opened: not an empty list, but "unknown" on
    // everything the records could name
    //   → Read::Unreadable { place, how: "closed" }
    // No folder, and no process of Claude Code runs: nothing of it is here
    //   → Read::Absent
    // No folder while one runs: its records are elsewhere (CLAUDE_CONFIG_DIR)
    //   → Read::Unreadable { place, how: "elsewhere" }
    // For each file:
    State::Session {
        pid, started,                                // names a process: its pid and start time
        state: Idle { since } | Working | Unknown,   // from status and status_since
        works_in: cwd,                               // names a folder
        comes_back: Yes | No | Unknown,              // its conversation is in projects/<id>.jsonl
        reopened_by: App | Elsewhere | Unknown,      // from entrypoint
    }
}

/// For each process under a session: its own, asked for, or unknown.
fn child(p: &Process) -> Child {
    // a shell its tool ran (shell-snapshots)         → Asked
    // its own git (protocol.ext.allow=never)         → Own
    // an MCP server that started with it             → Own
    // anything else: the general rule (over three minutes after it), the general holder's
}
```

**What this holder doesn't do:**
- **It doesn't decide.** It says "a session idle for 26 hours, working in folder X", never
  "it may be stopped".
- **It doesn't give a shared state its meaning.** "An open conversation holds its folder"
  and "a working session holds itself and what it was asked to run" are written once, in
  the general holder, for every holder.
- **It doesn't take a holding away.** "I hold nothing here" frees nothing; records not read
  are "unknown".
- **It doesn't choose resources.** Its holdings apply to every resource it names, in every
  provider.

**What moves to it from the providers:** `.claude/worktrees` from `discover.rs`; from
`procs.rs` the shell snapshots, its own git, `conversation_saved` and the test of
`entrypoint == "claude-desktop"`.

**The Claude app's holder, for comparison,** is a holder of its own, because its records
are in another place and format: its registry `git-worktrees.json`, read only at schema
version 2, and its list of sessions open in the app. What it makes: `vm_bundles`. The
states it reports: "a worktree held by a session" and "a session open in the app".

The fields `makes`, `records` and `child`, the types `State` and `Read`, and the move of
this knowledge out of the providers don't exist in the code yet. Today a holder is a
`Holder` with fields such as `running`, `chats` and `scratch`.

## 8. Cases the model must hold

Each is a test to be written. What the model requires, and whether the code holds it today.

| Case | What the model requires | Today |
|---|---|---|
| A folder is removed and made again at the same path between the dry run and the approval | The fingerprint names the folder itself, not only its path, so the approval no longer matches | No: an item's fingerprint is its last use, not the folder's identity |
| A process under a session is replaced by another, with the same number of processes | The approval names the processes shown, so it no longer matches | No: the approval names the session only (an open question below) |
| Two sessions share one MCP server | Stopping one never ends what the other uses; when that can't be told, the stop isn't offered | Not checked |
| A kind is off, and a resource of another kind contains it (a build folder inside a worktree) | An off kind is never acted on, also not through what contains it | Not stated by the model yet: to decide |
| One holder's records can't be read, or their format changed | An `unknown` holding on what they could name, said why; resources they can't name stay offered | Yes for Claude Code's and the Claude app's records |
| A folder and a folder inside it are chosen together, or two resources share data | No size is counted twice, and nothing is acted on twice | To check |
| A removal is cut off part way | The log shows what was done and what wasn't, and `restore` brings back what can come back | Yes for removal (rule 6 in [design.md](design.md)); a stop has no first line |
| The first action reached what the person needed | Nothing more is offered only because it may go | No: there is no goal yet (an open question in [design.md](design.md)) |

## Where the code doesn't match yet

- **The general holder lives inside the core** (`ENGINE_ASKS`, `ENGINE_ANSWERS`), and it
  includes "how much removing frees", which is a measurement. It is to be a file of its
  own, without the measurement.
- **A session's holdings are written in the processes provider** (`procs.rs`) for Claude
  Code alone, not read from its holder's file. By the model it moves to Claude Code's
  holder (section 7), with no change in which sessions are offered.
- **The worktrees provider knows Claude by its own code**: `discover.rs` tells a Claude
  Code worktree by `.claude/worktrees` in its path, and the worktree kind declares
  `sessions` and `desktop`, which are Claude Code's and the Claude app's records. By the
  model these come from the holder and apply to whatever it names, as `chat` already does:
  it is asked once for each holder that has a list of conversations.
- **A check no one answered counts as read.** The evidence set starts each question of a
  kind as `read` (`evidence.rs`, `of_item`), so a provider that leaves a check out looks
  like one that checked and found nothing. A check turned off (`off`) counts as clear too
  (`Check::clear`); no setting turns one off today.
- **Claude Code's records are read only from `~/.claude/sessions`.** `CLAUDE_CONFIG_DIR`
  isn't followed, and no folder is taken as no Claude Code, even while one runs.
- **There is no switch per kind yet**: only `skip`, for whole parts of the scan.
- **There are no general checks yet.** Checks several kinds share, such as recent use,
  are written in each provider.
- **The code says "blockers" and "facts"** where this model says holdings. The four types
  are the four answers (`outcome`).
- **The memory bar's grouping by program is called `memory::Holder`**, and the page's
  memory texts say a program "holds" memory. Neither is a holder or a holding; both are to
  be renamed.

## Open questions for the owner

- **The three-minute rule.** A process a session started within three minutes of itself
  counts as its own (approved on 2026-12-17; `child` in section 7). An unknown process
  started that early, such as a Python job, doesn't keep the session. Stricter: only a
  process told positively (an MCP server by name, its own git) is its own, and any other
  keeps the session. Safer, but most MCP servers are Python or Node processes with no
  "mcp" in their name, so most sessions would be kept.
- **What a stop's approval names.** It is made of the session's id, key, fingerprint and
  method, not of the processes under it. Looking again still keeps a session with a new
  process it was asked to run, but a new MCP server or its own git passes, and the stop
  gathers the processes under it again. Naming the processes shown (pid, start time, role)
  would make any change ask again.
