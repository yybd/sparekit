# The model

*English · [עברית](he/model.md)*

**The aim: the simplest model there can be.** As few concepts as possible, each basic,
together covering everything sparekit does, so that it is plain how to add a module, take
one out, keep one working, test one and document one. A new need is met with these concepts, not with a
new one; a concept is added only when none of these can say what is needed, and then with
the owner's word.

**Status:** set by the owner on 2026-12-20 as the definition to build on. Where the code
doesn't match it yet is listed at the end. The safety rules in
[design.md](design.md#safety-rules--every-module-keeps-them) stand above it: nothing here
weakens one.

## The concepts

Seven, and nothing else:

| Concept | What it is | In one line |
|---|---|---|
| **Resource** | one thing sparekit finds and shows, that one action may free | what may go, or is only shown |
| **Kind** | a family of resources under one rule | what is done with it, and what is checked |
| **Provider** | code that finds resources of its kinds, from one source | where they are |
| **Check** | code that looks at one thing and finds holdings | why they stay |
| **Holding** | a reason to keep a resource | what a check finds |
| **Holder** | what sparekit knows of one program that uses resources | whose they are |
| **Core** | the part that decides and acts | whether they go, and how |

**The whole model in one sentence:** providers find resources of kinds; checks find
holdings on them, reading the system and the records of programs, which holders teach
them to read; the core lets a resource go only when no check found a holding, and is the
only part that acts.

## 1. Resource

**A resource is one thing sparekit finds and shows, that one action may free** (a kind that
only shows has the action "show"). **It has a key, which finds it again, and a
fingerprint, which must be the same when it is acted on as when it was shown**: the
fingerprint tells the thing itself, so one made again under the same key is another.

| | Disk | Memory |
|---|---|---|
| What it is | a folder or a set of files, a worktree, a simulator, a runtime, a toolchain | a running process, with what it started |
| Its key | a path, a UDID, a toolchain's name | the pid and the start time |
| Freed by | moving to the Trash, deleting by the tool that made it, removing a worktree | stopping it |
| What freeing gives back | the bytes on the disk, measured after | at most the memory it takes, said before |

- **What an action reaches** is the resource with everything it frees with it: a folder
  with everything under it, a worktree with its files, a session with every process the
  stop ends.
- **A process's memory is what it takes, not what stopping it frees.** Its resident size
  counts the pages it shares in every program that shares them, and on macOS its
  compressed memory and its swap are counted together.
- **Not a resource:** what isn't one thing that sparekit finds and could free by one
  action: an amount of memory; the RAM's wired part; the system's cached files; what is
  inside a VM (the VM itself is a resource that only shows); a program in the memory bar
  that sparekit doesn't find as a resource.

## 2. Kind

**A kind is a family of resources under one rule.** It declares:

- **its action**, from the core's closed list (move to the Trash, remove a worktree, delete
  by the vendor's tool, stop, or only show);
- **the checks it chooses**, with their parameters ("used in the last 7 days");
- **what is lost and how it comes back**, in words, in all ten languages.

**A kind is the unit the user turns on and off.** `skip_kinds` in the settings lists the
kinds that are off. A resource of a kind that is off is still found and checked, so it
keeps protecting what contains it; it is only left out of the list after the core has
decided, never offered and never acted on, and a removal or a stop refuses one turned off since the scan. The report names
the kinds that are off. **An off kind is kept from indirect removal too**: an action that
would remove one inside what it reaches is kept, by a holding of type use (the user keeps
it), as "always keep" does; an action that doesn't reach it goes by its other checks
(decided by the owner on 2026-12-20). Turning one off keeps more and is saved at once; turning one on
offers more and is saved only after a yes in a dialog of the system. Both are written to the
log first. An id no kind has is an error in the settings, which stops every removal until it
is fixed; the id of a kind taken out is kept in the core's list of retired ids, which
settings may still name. On the page each kind has its switch.

## 3. Provider

**A provider is code that finds resources of its kinds from one source, and finds one
again by its key.** It decides nothing and acts on nothing.

- **One provider for each source**: git, `simctl`, the list of processes, a tool's
  folders. A kind found from a source a provider already reads is a new kind in that
  provider, not a new provider.
- **Every provider has one format**: its kinds, its words, `discover` and `find`.
- **A provider that fails finds nothing**, and nothing of its kinds is offered.

## 4. Check

**A check is code that looks at one thing and finds, for each resource it applies to,
the holdings there are — or says it couldn't look.** Only checks find holdings.

- **A check applies in one of two ways:**
  - **to every resource**, and no kind can refuse it: a file open in it, the user's
    "always keep", what programs' records say they hold, whether this system can carry out
    the kind's method here (asked of the platform for that one method), whether it frees
    enough;
  - **to the kinds that choose it**: recent use, a process running from it, uncommitted
    changes, a finished package in a build folder.
- **A check says for each resource whether it applies**, by its own rule: a file open in it
  doesn't apply to a process, which has no place on the disk. "Doesn't apply" comes only
  from that rule, never from a missing answer.
- **A check is written once, wherever many kinds need it.** A check only one kind needs
  may live with its provider; it is still a check, and the core asks it as any other.
- **Every check starts as not looked at.** Only its answer changes that. A check that
  wasn't asked, couldn't look, was cut off or is turned off is an `unknown` holding.
- **A partial answer is an unknown answer** wherever what is missing could change the
  decision: a process whose working folder was read but whose open files couldn't be is
  an `unknown` holding on every resource it could be using. A process known to have ended,
  or one outside what the check is meant to see, is not.
- **What a check is meant to see bounds it.** Another user's processes are outside what
  any check sees, on every system: that is said in the scan, not held.

## 5. Holding

**A holding is any reason to keep a resource.** It has one of four types, which only
decide how it is shown and answered:

| Type | What it means | Examples | Answer |
|---|---|---|---|
| **Use** | something uses it, now, lately or by name | a file open in it, a session working in it, recent use, a project that names it | `protected` |
| **Value** | it holds something that would be lost | uncommitted changes, a finished package, a file no build makes | `protected` |
| **Unknown** | a check didn't look | records that can't be read, processes that can't be listed | `missing` |
| **Review** | nothing keeps it, but the action isn't sparekit's here | a locked worktree, a cache its tool cleans, an action this system can't do, too little freed | `review` |

A resource with no holding is a `candidate`. With several, the strongest answer wins:
use and value over unknown, unknown over review.

## 6. Holder

**A holder is what sparekit knows of one program that uses resources:** how to tell its
processes, where it makes what it makes, and, if it keeps records of what it uses, how to
read them. Claude Code and the Claude app are two programs, so two holders.

- **A holder finds no holding.** It reads records into states ("a session idle since 26
  hours, working in folder X"). The check that applies to every resource reads every
  holder's states, and says what each state holds, once for every program.
- **A holder tells each process under a session apart, as one of three**: `Own`, a process
  of the program itself, told positively (an MCP server by name, its own `git`), which
  keeps nothing while there is no work in it and nothing else uses it; `Asked`, work it
  was asked to run, which holds it (use); `Unknown`, whose role can't be told, which is an
  unknown holding. When a process started can help tell it, never prove its role (decided
  by the owner on 2026-12-20, in place of the three-minute rule of 2026-12-17). A session
  kept for too many unknown processes is answered by teaching its holder to tell them.
- **Records name what they hold**: a path, a pid. What they hold applies to every
  resource they name, in every provider.
- **Records that can't be read are an `unknown` holding** on everything they could name,
  never an empty list. Records not found while the program runs are records that can't be
  read: it may keep them elsewhere (Claude Code under `CLAUDE_CONFIG_DIR`).
- **A claim is records in sparekit's own format**, written by any program sparekit has no
  holder for: a JSON file that names a path it holds until a time. A claim only keeps.
- **A program with no records still has a holder** when sparekit must tell its processes
  (Gemini CLI, Aider): what it holds is then found by checks that read the system.

## 7. Core

**The core decides and acts. It finds no holding and knows no kind and no program.** It
works in one order, so that what is shown never changes what is protected: providers find
every resource, a kind that is off included; it knows what each action would reach; it
asks the checks; it decides; and only then it leaves out of the list what is off, and a
row inside another that already goes (a build folder in a worktree that goes whole). For
every resource it:

1. **asks** every check that applies to it;
2. **decides**: the resource may go only when no check found a holding;
3. **acts**, and is the only part that does: it finds the resource again through its
   provider (the same key, the same fingerprint, every check asked again), matches the
   approval against what is there now, carries out one method, writes the log before and
   after, and measures what was freed.

- **Closed lists**: the actions, the methods that carry them out, and the kinds a policy
  may name. A kind chooses from them; adding to any needs the owner's word.
- **An approval** is a person's yes to exactly what they were shown, or a policy installed
  beforehand, and **it covers everything the action reaches**. A stop's approval names the
  session and every process the stop ends, each by its pid, start time and role, and the
  method. Right before acting the core looks at all of it again: another identity, or a
  process added or gone, needs a new approval, and a process that became busy keeps it.
  A change in memory or CPU alone doesn't.
- **A policy only narrows**: it names kinds from its closed list, and never acts on a kind
  that is off. That list holds only kinds that come back by themselves, as a build makes
  them again; `agent-temp` is not one, since a scratch folder may hold the user's own
  draft (decided by the owner on 2026-12-20). A person may still remove one, when asked.
- **The platform** is how the core looks and acts on each system. **The model is the same
  on every system: the platform gives facts and carries out the methods it supports;
  checks read the facts, and only the core decides. A fact it can't give, or a method it
  doesn't support, never lets an action go.** It is part of the core, not a concept of its
  own, and the only code that names a system (`platform/`; a test holds that line):
  - **it gives facts**: who works inside a folder, the processes, the memory each takes,
    where a program keeps its data, whether a person can be asked;
  - **it says, for each method, whether it can carry it out here**: moving to the Trash,
    stopping a process, bringing back. One it can't is a `review` holding on what would
    need it; a fact it can't give is an `unknown` holding;
  - **it carries out the methods**: one method, such as moving to the Trash, by the
    desktop's trash, the Recycle Bin, or sparekit's own trash where there is none.
  - **A kind whose source a system doesn't have** (simulators on Linux) is not found there,
    so not shown. **A kind whose source it has, not opened there yet** (`ONLY_KINDS`), is
    shown with a `review` holding. One holder serves a program on every system: the
    platform says where its data is, and a difference in its records' format is the
    holder's.

## 8. Rules

1. **Only checks find holdings; only the core decides and acts.**
2. **Holdings only add.** Nothing takes a holding away that a check found.
3. **What wasn't looked at holds.**
4. **Adding keeps more; whatever may let more go needs the owner.** Adding a check, a
   holding, a holder or a kind that only shows needs no one's word. Any change to a module,
   taking it out included, that may let more go needs the owner's word: removing or
   weakening a check, removing a holder (what only its records held), letting a kind act,
   or a rule by which a holding covers less than everything it names (an idle session's
   worktree holds its work but not its ignored build folders after 7 days). Such a change
   runs the same fixture before and after, and names every resource offered after and not
   before.
5. **Everything breaks toward keeping.** A provider that fails finds nothing; a check that
   fails is unknown; a holder that can't read is unknown.
6. **An action goes only when it is known what it reaches, everything it reaches passed
   the checks it needs, and the approval covers all of it.** The same for a folder, a set
   of files, a worktree, a simulator, a process and any agent's session.

## 9. Modules: adding, taking out, keeping, testing

| | Add | Take out | Keep working | Test |
|---|---|---|---|---|
| **Kind** | a line in the provider of its source: action, checks chosen, words. A new kind only shows until the owner's word | the user's switch (`skip_kinds`); in code, delete the line and keep its id as retired | its words in ten languages; the checks it chooses exist | its provider's test, in a temp dir it made |
| **Provider** | only for a new source: `discover` and `find` | delete it and its kinds | a source that changes finds nothing until fixed | real files in a temp dir; never a real worktree |
| **Check** | free: it only keeps more | the owner's word | every failure says "couldn't look" | that it finds the holding, and that a failure is unknown |
| **Holder** | one file for the program | the owner's word: what only its records held may be offered; the fixture before and after | a changed record format reads as unknown until the holder follows it | fixture records in a temp dir: read, broken, absent, elsewhere |
| **Platform** (a system, part of the core) | one file in `platform/` that gives the facts and says which methods it can carry out; then kinds open in the order below, each only showing until the owner's word | its kinds go back to only showing | a fact that fails is unknown; a method it can't carry out is review | the shared cases (section 12) on that system, in a container and on a real machine, and tests of its own |

**The order a system opens in**, each step only after the one before passed on a real
machine of it: 1. scan only; 2. its facts checked: paths, who works inside a folder, the
processes, compared by hand with the system's own tools; 3. moving to the Trash and bringing
back; 4. kinds that come back by themselves; 5. worktrees and the other kinds that hold
work; 6. stopping processes, as far as the system can.

**Every module is documented in its own code**, beside its declaration, under the same
headings for every module of a sort, saying only what the declaration can't (one fact
is never kept in two places) and ending with the tests that hold it, by name; a test fails
when a heading is missing or a named test doesn't exist. No module has a page of its own. The headings are in
[adding.md](adding.md#documenting-a-module).

**The core's tests hold the rules for every module:** every kind's checks exist, every
holding a module can find is declared and has words in every language, a check not
answered is unknown, and nothing acts without its line in the log.

## 10. An example: a kind

An illustration, not code that exists: Xcode's DerivedData.

```rust
Kind {
    id: "xcode-derived",            // also its key in skip_kinds, the report and the page
    name: "Xcode DerivedData",
    action: Action::Trash,          // from the closed list
    checks: &[
        Check::Recent { days: Rule::ToolDays,
                        paths: &[".", "info.plist", "Logs/Build", "Index.noindex", "Build/Products"] },
        Check::ProcessInside,       // Xcode building in it
    ],
    loses: "derived_data",          // build products, the index, the build logs
    comes_back: "cb_derived",       // products and index: the next build, with a full
                                    // re-index; the old build logs never come back
}
```

Not in it, because they apply to every resource: a file open in it, "always keep", what
programs' records say, whether the Trash is there, whether it frees enough. In its provider
(the caches provider), because they are how it finds: walking
`~/Library/Developer/Xcode/DerivedData`, naming each folder from its `info.plist`, and
`find`. A build folder (`build-dir`) chooses the same checks and two more only it needs, a
finished package in it and a file no build makes, both of type value.

## 11. An example: a holder

An illustration, not code that exists: Claude Code.

```rust
Holder {
    id: "claude", name: "Claude Code",
    programs: &["claude"], packages: &["@anthropic-ai/claude-code"],   // telling its processes
    makes: Makes {                                                      // where it makes things
        worktrees: Some(".claude/worktrees"),
        scratch: Some(|| temp().join("claude-{uid}")),
        data: &[("Claude Code", ".claude/projects", "chats")],
    },
    records: &[                                                         // what it keeps, and how to read it
        Records { place: "<config>/sessions/<pid>.json", read: read_sessions },
        Records { place: "<config>/projects/", read: read_conversations },
    ],                                                                  // <config>: CLAUDE_CONFIG_DIR, or ~/.claude
    child: Some(child),                                                 // its own process, or one it was asked to run
}

fn read_sessions(..) -> Read<Vec<State>> {
    // can't be opened                    → Read::Unreadable { place, how: "closed" }
    // not there, and none runs           → Read::Absent
    // not there while one runs           → Read::Unreadable { place, how: "elsewhere" }
    // each file → State::Session { pid, started, Idle{since} | Working | Unknown,
    //                              works_in, comes_back, reopened_by }
}

fn child(p: &Process) -> Child {
    // a shell its tool ran (shell-snapshots) → Asked;  its own git → Own;
    // an MCP server, by name                 → Own;   anything else → Unknown
}
```

It says what is; it never says what may go. The Claude app is another holder: its records
are the registry `git-worktrees.json`, read only at schema version 2, and its open sessions;
it makes `vm_bundles`.

## 12. Cases the model must hold

Each is a test to be written, and **every case runs on every system**: the same cases are
the shared tests of each platform.

| Case | What the model requires | Today |
|---|---|---|
| A folder is removed and made again at the same path between the dry run and the approval | the fingerprint names the folder itself, so the approval no longer matches | no: an item's fingerprint is its last use |
| A process under a session is replaced, with the same number of processes | the approval names every process the stop ends, so it no longer matches | no: the approval names the session only |
| Two sessions share one MCP server | stopping one never ends what the other uses; when that can't be told, no stop is offered | not checked |
| A kind is off, inside a resource of another kind | an action that would remove it is kept; one that doesn't reach it goes by its other checks | no: there is no switch per kind yet |
| A holder's records can't be read, or changed format | unknown on what they could name, said why; the rest stays offered | yes for Claude Code and the Claude app |
| A folder and one inside it chosen together, or two resources sharing data | nothing counted twice, nothing acted on twice | to check |
| A removal cut off part way | the log shows what was done; `restore` brings back what can come back | yes for removal; a stop has no first line |
| The first action reached what the person needed | nothing more is offered only because it may go | no: there is no goal yet ([design.md](design.md)) |
| A file is open in a resource | the resource is kept (use) | yes on macOS and Linux |
| Something needed can't be read on this system | an unknown holding | yes on macOS and Linux when nothing can be read |
| A process's working folder is read but its open files can't be | an unknown holding on what it could be using | no on Linux: the open files are skipped without a word (`procfs.rs`) |
| A worktree holds a build folder of a kind that is off | the worktree is kept, and says why | no: there is no switch per kind yet |
| The system can't carry out the kind's method | a review holding: shown, not offered | in part: `no_trash`, `not_here` give missing |
| A process under a session whose role can't be told | the stop is kept | no: the three-minute rule |
| Bringing back to a path something now holds | refused, nothing overwritten | yes (`restore.rs`) |

## Where the code doesn't match yet

- **Checks are not one thing yet.** What applies to every resource sits in the core
  (`ENGINE_ASKS`, `ENGINE_ANSWERS`) with the measurement; checks several kinds share,
  such as recent use, are written in each provider; a kind lists question ids, not checks.
- **A check not answered counts as looked at.** The evidence set starts each question as
  `read` (`evidence.rs`, `of_item`), and `off` counts as clear (`Check::clear`).
- **Holders find holdings themselves.** A session's holdings are written in the processes
  provider (`procs.rs`), for Claude Code alone; the worktrees provider tells a Claude Code
  worktree by `.claude/worktrees` (`discover.rs`), and the worktree kind asks Claude's
  records as questions of its own.
- **Claude Code's records are read only from `~/.claude/sessions`**: `CLAUDE_CONFIG_DIR`
  isn't followed, and no folder is taken as no Claude Code.
- **Agents with no records have no holder**: their names are in `holders.rs` as programs.
- **"Can't be done here"** (`not_here`, `no_trash`) is kept as `missing`, not `review`;
  "frees too little" and "another disk" already give `review`.
- **Two value holdings give `review`, not `protected`**: a finished package in a build
  folder (`release_files`) and a file no build makes (`build_local_files`). Both keep the
  resource.
- **There is no list of retired kind ids.**
- **A policy's cap counts a resource of unknown size as nothing**; by the model it is left.
- **A partial read of a process's open files on Linux counts as read.** `open_files` in
  `procfs.rs` skips a process's `fd` folder that can't be listed, and the process stays in
  the list with only its working folder: a file it holds open there is not seen.
- **The platform doesn't answer per method.** It has `can_change` (every action or none)
  and `ONLY_KINDS` (a whole kind), and whether there is a trash folder; it doesn't say
  whether it can stop a process or bring something back.
- **No test holds the documentation form**, and the modules' comments don't follow it yet.
- **There is no switch per kind**: only `skip`, for whole parts of the scan; a policy run
  turns `caches` and `ai` on whatever `skip` says.
- **`worktree-builds` is a provider of its own**, though its source is the worktrees
  provider's: git.
- **Names that clash with the model:** "blockers" and "facts" for holdings; the report's
  `holders` field, which lists every process in a folder; `memory::Holder` for a program's
  share of memory; `held` for sparekit's own trash; `model::Check` for an entry of the
  evidence set.
- **A stop writes one line to the log, after**, not one before and one after.
- **A process under a session that started within three minutes of it counts as its own**
  (`WITH_IT` in `procs.rs`): by the model only one told positively is `Own`, and any other
  is `Unknown`.
- **A stop's approval names the session only** (`token_of`: its id, key, fingerprint and
  method), and the stop gathers the processes under it again.
- **The kinds a policy may name include `agent-temp`** (`policy::KINDS`).

## Decided by the owner on 2026-12-20

The four open questions of this page, each by rule 6, with no new concept: `agent-temp` is
out of the kinds a policy may name; an off kind is kept from indirect removal; the
three-minute rule no longer lets a stop go, and a process is `Own`, `Asked` or `Unknown`;
a stop's approval covers every process it ends.
