# Architecture

How sparekit is built, and where each rule lives. The words it is built on, resource,
holding, holder and core, are defined in [model.md](model.md). The safety rules are in
[design.md](design.md#safety-rules--every-module-keeps-them); every field of a provider and
a holder is in [providers.md](providers.md); adding one, step by step, is in
[adding.md](adding.md).

## The rule

**The resource says what to check, and checks. The core only decides whether everything
passed, and only the core removes.**

Everything outside the core can make sparekit know more. Nothing outside it can permit a
removal or carry one out.

## Four parts

```
 interfaces       the page          the CLI          the MCP server
                      \                |                 /
                       ask for a scan, show it, ask a person, ask to remove
                                        |
 core        closed lists · four questions · the verdict · removing
              ^                        ^                        |
              | resources, with        | who uses               | only the core
              | what to check          | each one               | removes
              | and the answers        |                        v
 resource providers               resource holders          the disk, the
 worktrees · caches and builds    Claude · Codex · Cursor    processes
 AI models · agents' scratch      Antigravity · Gemini …     (by a method of
 devices and VMs · worktree       claims: a file, no code    the closed list)
 builds · processes
```

- A **resource** is what sparekit may free by one action: on the disk a folder, a worktree,
  a simulator; in memory a running process. Every one has the same structure (`Resource`,
  `model.rs`).
- A **resource provider** finds resources of the kinds it declares, says what to check
  about each, and checks. In code, a `Provider`.
- A **resource holder** is a kind of program sparekit knows how to ask what it holds. In
  code, a `Holder`. A **claim** is a holder that declares itself in a file, with no code.
  What *holding* is, on the disk and in memory, is in
  [What each word means](#what-each-word-means-on-the-disk-and-in-memory).
- The **core** decides whether a resource may go, and is the only part that removes.

### The core

It holds four things, and nothing else:

1. **The two closed lists.** The *actions* (`Action`, `provider.rs`): show, trash, vendor,
   stop, worktree. The *methods* that carry them out (`Method`, `model.rs`): `trash`,
   `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall`, `terminate`,
   `simctl-shutdown`, and `worktree`, the worktree transaction. Each action allows only
   its own methods; show allows none. A
   provider chooses from these lists. Adding to either is a change to the core, with the
   owner's word.
2. **Four questions, the same for every resource it may remove** (`ENGINE_ASKS`,
   `ENGINE_ANSWERS`): is a program using it now (a file open in it), is it on the user's
   "always keep" list, does a claim hold it, and how much does removing it really free.
   They are asked whatever the provider, in one place (`evidence::ask_use`, the passes in
   `scan`). Which apply depends only on the action (`Action::engine_asks`): of a process,
   which has no files to be open, claimed or freed, the core asks only "always keep".
3. **The verdict** (`evidence`): one function gathers the answers by the provider's
   declaration and decides. A resource may go only when every question was read and found
   nothing. It knows no resource. A test build stops when the verdict and the evidence
   set disagree.
4. **Removing** (`remove.rs`; by a policy approved beforehand, `policy.rs`): the look again before removing, the person's approval
   matched against what is there now, the method carried out, the log, and what was freed.
   A worktree is removed by the worktree transaction: copy out the ignored files git
   doesn't keep, write the intent, `git worktree remove`, check what happened. It is how a
   worktree is removed, as moving to the Trash is how a folder is; it decides nothing.

### Resource providers

A resource provider finds resources and is the authority on them (`provider::ALL`, one file each):
worktrees, which run first and leave what they found for the providers that read them,
caches and build output, AI models and agents' data, agents' scratch folders, simulators,
emulators and VMs, the build folders of worktrees, and running processes.
For each kind it finds, it declares:

- its **name** and its **action**;
- the **questions** it asks of it (`asks`), beyond the core's four;
- for each question, the **facts** that answer it (`answers`);
- the **words** of those facts in English (`words`); every language is in `lang/*.json`.

Its code does the checking: `discover` finds, `find` looks again at one resource before it
is removed. It adds `Source`s for what it looked at. It never decides and never removes.

### Resource holders

A resource holder is a kind of program that holds resources and can be asked which:
Claude Code, Codex, Cursor, a private tool (`holders::ALL`, one file each in `holders/`). Its file says how to tell it (the programs
and apps it runs as) and how to ask it what it uses. Every part is optional: where it makes
worktrees, its list of conversations, a registry of the worktrees its sessions hold, its
sessions running now, those not archived, its scratch folder.

A holder adds facts. It never frees anything: that an open conversation holds its folder,
and that a list that can't be read keeps everything, are the core's rules, the same for
every holder.

A **claim** (`claims.rs`) is a holder that declares itself in a file, with no code. It can
only keep.

### Interfaces

How sparekit is talked to: the page (`web.rs`, `page.html`), the CLI (the `sparekit`
crate), and the MCP server (the `sparekit-mcp` crate). Which MCP clients there are, and how
each is connected, is in `interfaces/mcp.rs`. That a program is an MCP client says nothing
about whether it is a holder, and the other way round.

Beside the four parts, **the platform** (`platform/`) is every question asked of the system:
no file outside it names a system, calls one or runs one of its programs. Today it answers
for macOS. The plan for Linux and Windows is in [systems.md](systems.md).

## One structure for every resource

Every resource is a `Resource` (`model.rs`): its id, kind, name and key, its place on disk or
its memory, its blockers, facts and evidence set, its method and its verdict. What only one
kind has is in its part: `worktree` (its git and its sessions) or `session` (an agent's
running session). `Worktree` and `AgentSession` are names for a `Resource` of those kinds.

A resource is named the same way whatever its kind: its `key` names it for good (a path, a
simulator's UDID, a process's pid and start time), its `id` is a short hash of its kind and
key, and its `fingerprint` is what must be unchanged when it is looked at again before
removal. The report (version 5) lists them by what is done with them: worktrees, other
disk resources, processes and sessions, all of the one structure.

## One resource, from finding to removal

1. A **provider** finds it, of a kind it declared, with the facts it found.
2. The **core** admits it: a kind not declared, or a method its action doesn't allow,
   makes it shown only.
3. **Holders** add what they know: open conversations, running sessions, worktree
   registries, claims.
4. The **core** asks its four questions.
5. The **core** builds the evidence set: every question, where its answer came from,
   whether that was read, and what it found.
6. The **core** decides: it may go only when every question was read and found nothing.
7. A **person** approves what they saw, on the page, in a terminal or through an agent.
8. The **core** looks again through the provider: the same resource, the same
   fingerprint, its four questions asked again, the approval matching what is there now.
9. The **core** removes it by one method of the closed list, logs it, and measures what
   was freed.

## The evidence set

| | Whose |
|---|---|
| Which questions a kind asks | the provider (`asks`) |
| Which facts answer each question | the provider (`answers`) |
| The code that checks | the provider |
| The four questions the same for every resource | the core |
| Gathering the answers, and the verdict | the core: one function, the same for all |

The resource says what to check and checks; the core only decides whether everything
passed. Written into every provider, the verdict would be one safety rule in many copies,
and a mistake in one would permit a removal.

## What keeps it safe

- The core's four questions are asked of everything it may remove, whatever the provider.
- **What wasn't read keeps.** An answer that couldn't be read, or a fact its provider
  didn't declare, keeps the resource.
- **A new kind starts as show.** Moving it to removing is one line in its declaration,
  with the owner's word: that is where whether it asks enough, recent use above all, is
  reviewed.
- Removal is by the closed list only, after a look again and a person's approval.

## Adding

Step by step, with a whole example of each: [adding.md](adding.md). In short:

**A resource provider.** A file with a `Provider`: its kinds (name, action, questions), the facts
that answer each question and their English, `discover` and `find`. A line in
`provider::ALL`, and the words in `lang/*.json`. Its kinds start as show. The tests say what
is missing.

**A resource holder.** A file in `holders/` with a `Holder`: id, name, the programs and apps it runs
as, and whichever parts it has. A line in `holders::ALL`. No text in any language names it.
A tool that wants no code writes a claim instead.

**An MCP client.** A function in `interfaces/mcp.rs` that says whether the client is on
this machine, whether sparekit is connected to it, and how to connect it; a line in
`CLIENTS`.

## Where each thing is declared

| What | Where | Held by |
|---|---|---|
| A kind's name, action and questions | the provider's `kinds` | `every_kind_asks_questions_there_are_and_each_has_its_answers`; `admit_one` |
| The methods an action allows | `Action::methods` (core) | `admit_one` refuses any other |
| The core's four questions and their facts | `ENGINE_ASKS`, `ENGINE_ANSWERS` (core) | asked of every resource it may remove |
| The facts that answer each question | the provider's `answers` | a test build stops on a fact nobody declared |
| The words of facts and kinds | the provider's `words`, each kind's `name`, `lang/*.json` | `every_fact_has_its_words_on_the_page` |
| What a provider looked at | the `Source`s it adds | shown the same way on the page and in the CLI |
| How a holder is told and asked | its file in `holders/` | `a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable` |
| MCP clients | `interfaces/mcp.rs`, `CLIENTS` | |
| Every declared fact, kind, question and source in all ten languages; no retired word | | `contract.rs` |
| What every resource carries, whoever found it: every provider run together on one made-up machine | | `tests/providers.rs` |

## Words

One word for each thing, in code, documents and the page.

| Word | What it is | Not |
|---|---|---|
| **resource** | What sparekit may free by one action: a folder, a worktree, a simulator, a running process. `Resource` in code; on the page, where a person reads it, an "item" | thing, entry; an amount of memory in the RAM |
| **kind** | A family of resources under the same rules: `build-dir`, `sim-device` | category, type |
| **resource provider** | Finds resources of the kinds it declares, says what to check, and checks. `Provider` in code; "provider" for short | module, scanner, source |
| **hold** | A program's use of a resource that is a reason for it to stay | use |
| **resource holder** | A kind of program sparekit knows how to ask what it holds. `Holder` in code; "holder" for short. Never a running instance of it | adapter; agent, except where it is one; any program that uses memory |
| **program** | Anything running, as the page names it, holder or not | |
| **claim** | A holder that declares itself in a file, with no code | lock |
| **interface** | How sparekit is talked to: the page, the CLI, the MCP server | link, connection |
| **action** | What may be done with a kind: show, trash, vendor, stop, worktree | method |
| **method** | The command that carries out an action: `trash`, `simctl-delete` | action |
| **question** | One check made before an action | condition, rule |
| **fact** | One sentence as data: a code and its values | reason, message |
| **evidence set** | Every question of one resource, where its answer came from, and what it found | |
| **verdict** | The core's decision on an evidence set | |
| **source** | What a provider looked at in a scan | scope |

## What each word means on the disk and in memory

The words above mean one thing each. This is what each one is on the disk and in memory,
so that nothing built on them has to guess.

**Holding.** A program *holds* a resource when its use of it is a reason the resource must
stay. Using is not holding: every program uses memory, and a program that reads a folder
now and then doesn't hold it. Holding is only what sparekit can see and name: a file open
in it, a conversation that works in a folder, a session's record, a claim, a process that
started another and still runs.

**A holder is a kind of program, never a running one.** It is a file in `holders/`, or a
claim: how to tell the program, and how to ask it what it holds. Claude Code is a holder. A
session of Claude Code running now is not: it is a resource, and the holder's file is how
sparekit reads what that session holds. A program sparekit has no file for is not a
holder, however much it uses: Chrome is not one.

**Holding is found in two ways, and the holder is for the second.**

1. **From the resource's side, by signs any program leaves.** A file open in a folder, a
   terminal, a window, a parent that still runs, an open connection. The system shows
   these to anyone who asks, whoever the program is. The core asks one of them of every
   resource (a file open in it), and each provider asks those of its kind. So a program
   can hold without being a holder: a terminal holds its shell, an editor holds the folder
   it has a file open in, and no file in `holders/` names either of them.
2. **From the program's side, by its own records.** Some holding leaves no sign: a
   worktree a Claude Code session works in, with no file open in it now, looks abandoned to
   the system. Only Claude's own records say it is in use: its list of conversations, its
   registry of worktrees, the status of each session. Reading them takes knowing where the
   program keeps them and how they are written. That knowledge is the holder.

**Why a holder is a file of its own, and not code in the providers.** What one program
knows reaches many providers. Claude's records tell the worktrees provider which worktree
a conversation works in, the scratch provider which folder belongs to a session still
alive, the agents' data provider where Claude keeps its data, and the processes provider
which process is a session. Written into each provider, every agent would be code in every
provider, a new agent an edit to all of them, and one missed place a hole. As a holder it
is written once, the core hands what it says to every provider, and a new agent is a new
file.

So a provider knows a kind of resource and asks who touches it by the signs; a holder
knows a program and tells what it holds by its records; the core puts the two together and
decides by one rule for every holder. A holder makes no rule: it is a source of facts, and
there is one only for what no sign can show.

**A holder only adds.** It adds reasons to keep, and never takes one away. A holder that
says it holds nothing doesn't free what a provider found held by a sign, and a holder's
list that can't be read isn't an empty one: it keeps everything. A wrong holder can only
keep something that could have gone.

**A holder also says where the program keeps what it makes**: the folder it makes
worktrees in, the folder its sessions make scratch folders in, where its data is on the
disk. That isn't holding. It lets providers find those resources and say whose they are:
"a scratch folder of a Claude Code session", "a worktree an agent made".

**A resource is what sparekit may free by one action, and has a key that names it for
good.** What takes room but no action of the closed list frees is not a resource: the RAM's
wired part, the files the system caches, the images inside a VM.

| | Disk | Memory |
|---|---|---|
| **Resource** | a folder or a set of files, a worktree, a simulator, a runtime, a toolchain | a running process with what it started: an emulator, a simulator, a forgotten server, a session. Not an amount of memory in the RAM |
| **Its key** | a path, a UDID, a toolchain's name | the pid and the start time |
| **Freed by** | `trash`, `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall`, `worktree` | `terminate`, `simctl-shutdown`: stopping it |
| **What it frees** | the bytes on the disk, measured after | its resident memory and its swap, said before and not measured |
| **What holds it** | a program with a file open in it; a holder whose conversation, session or registry names it; a claim | the process that started it, while that runs: a session holds what it was asked to run, a terminal its shell, Xcode a simulator, Android Studio its emulator. A **forgotten** process is one nothing holds: what started it has ended |
| **What a holder says** | its worktrees, conversations, registry and scratch folders | its sessions running now (Claude Code's only, today) |
| **A claim** | names paths, and keeps what is at, under or holding them | none: a claim names paths only |
| **Its providers** | worktrees, caches and builds, AI models and agents' data, agents' scratch, devices and VMs, worktree builds | processes (`procs.rs`) |

**One process, two words.** A session is a resource (kind `proc-session`): it may be
stopped. Its program is a holder: what the session holds is read through that holder's
file. Both are true at once and mean two different things: the holder is the program's
declaration, the resource is the instance running now.

**A program that uses memory and that sparekit may not stop is a program, and no more**:
not a resource and not a holder. The memory bar names the programs that take most of each
part of the RAM. There they are programs, and decide nothing.

## Not built yet

So that this page says what is, not what will be:

- A worktree's facts are worded with the core's, not in its provider's file: some need more
  than a template can say.
- The memory bar's grouping by program is `memory::Holder` in code: it shares the word and
  is no holder. It is to be renamed, and the page's memory texts, which say a program
  "holds" memory, are to say it takes it.
- What makes a session stoppable is written in `procs.rs` for Claude Code alone, not read
  from its holder's file: a proposal, not approved,
  [proposal-process-holders.md](proposal-process-holders.md).
