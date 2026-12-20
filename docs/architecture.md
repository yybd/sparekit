# Architecture

*English · [עברית](he/architecture.md)*

How sparekit is built from the seven concepts of [model.md](model.md), and where each one
lives in the code. This page doesn't define them again. The safety rules are in
[design.md](design.md#safety-rules--every-module-keeps-them). Every format is in
[providers.md](providers.md); adding, taking out, keeping and testing each module is in
[adding.md](adding.md). Where the code doesn't match the model yet is listed in
[model.md](model.md#where-the-code-doesnt-match-yet).

## The rule

**Providers find resources; checks find holdings; the core decides and is the only part
that acts.**

A provider, a check or a holder can make sparekit keep more. None of them can let a
resource go, and none of them acts ([model.md](model.md#8-rules)).

## The parts

```
 interfaces     the page            the CLI              the MCP server
                    \                  |                     /
                     ask for a scan, show it, ask a person, ask to act
                                       |
 core          ask every check · decide · act (closed lists, the log, the platform)
                ^                      ^                            |
                | resources of         | holdings, or               | only the core
                | their kinds          | "couldn't look"            | acts
                |                      |                            v
 providers                         checks                       the disk, the processes
 worktrees · caches ·              to every resource:           (by one method of the
 AI · scratch · devices ·          an open file · always keep · closed list)
 worktree builds ·                 records · can be done here ·
 processes                         frees enough
                                   to kinds that choose them:
                                   recent use · a process inside ·
                                   uncommitted changes …
                                       ^
                                       | states read from records
                                   holders
                                   Claude Code · the Claude app ·
                                   Codex · Cursor · claims …
```

### Providers

One file each, in `provider::ALL`, in the order they run: worktrees (first: others read
what it found), caches and build output, AI models and agents' data, agents' scratch
folders, devices and VMs, worktrees' build folders, and processes. One provider for each
source. Each declares its kinds, finds resources of them, and finds one again by its key.
It decides nothing and acts on nothing. The format is in
[providers.md](providers.md#a-provider).

### Checks

Each check looks at one thing and finds, for each resource it applies to, the holdings
there are, or says it couldn't look ([model.md](model.md#4-check)). It applies to every
resource, or to the kinds that choose it. A check is written once, wherever many kinds need
it; one only a single kind needs may live with its provider, and the core asks it as any
other. The format is in [providers.md](providers.md#a-check).

### Holders

One file each in `holders/`, in `holders::ALL`: one for each program that uses resources
([model.md](model.md#6-holder)). A holder tells the program's processes, says where it
makes things, and reads its records into states. It finds no holding: the check that
applies to every resource reads every holder's states and says what each holds. A claim
(`claims.rs`) is records in sparekit's own format, for a program sparekit has no holder
for. The format is in [providers.md](providers.md#a-holder).

### The core

[model.md](model.md#7-core) says what it does. Where it is:

- **The closed lists.** The actions (`Action`, `provider.rs`) and the methods that carry
  them out (`Method`, `model.rs`). Each action allows only its own methods:

  | Action | Methods |
  |---|---|
  | `show` | none: shown, never offered |
  | `trash` | `trash` |
  | `vendor` | `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall` |
  | `stop` | `terminate`, `simctl-shutdown` |
  | `worktree` | `worktree`: copy out the ignored files git doesn't keep, write the intent, `git worktree remove`, check what happened |

  The kinds a policy may name are the third closed list (`policy.rs`). Adding to any needs
  the owner's word.
- **Asking and deciding** (`evidence`): one function asks every check that applies to a
  resource and decides on it. It knows no kind and no program.
- **Acting** (`remove.rs`; by a policy installed beforehand, `policy.rs`): finding the
  resource again, matching the approval against what is there now, the method, the log,
  and what was freed.

### The platform

Every question asked of the system is in `platform/`: no other file names a system, calls
one or runs one of its programs. It answers and carries out methods; it decides nothing.
Today it answers for macOS and Linux; what each system has, and the plan for Windows, are
in [systems.md](systems.md).

### Interfaces

How sparekit is talked to: the page (`web.rs`, `page.html`), the CLI (the `sparekit`
crate) and the MCP server (the `sparekit-mcp` crate). Which MCP clients there are, and how
each is connected, is in `interfaces/mcp.rs`. That a program is an MCP client says nothing
about whether it has a holder, and the other way round.

## One structure for every resource

Every resource is a `Resource` (`model.rs`), whoever found it: its id, kind, name, key and
fingerprint, its place on the disk or its memory, the holdings found on it and by which
check, its method and its answer.

- **`key`** finds it again: a path, a simulator's UDID, a process's pid and start time. It
  is where to look, not proof that it is the same thing: that is the fingerprint's.
- **`id`** is a short hash of its kind and key.
- **`fingerprint`** must be the same when it is acted on as when it was shown, and tells the
  thing itself: one made again under the same key is another.

The report (version 5) lists resources by what is done with them: worktrees, other
resources on the disk, processes and sessions, all of the one structure.

## One resource, from finding to acting

1. A **provider** finds it, of a kind it declared, with a source for every place it looked.
2. The **core** admits it. A kind not declared, or a method its action doesn't allow,
   makes it shown only. A resource of a kind that is off stays in every step below, so it
   keeps protecting what contains it; it is left out of the list only at the end.
3. Each **holder** reads its records into states. Records that can't be read are kept as
   such, never as an empty list.
4. The **core** asks every **check** that applies to it: those that apply to every
   resource, and those its kind chose. Each starts as not looked at; only its answer
   changes that.
5. The **core** decides: a `candidate` only when no check found a holding; otherwise the
   strongest answer ([model.md](model.md#5-holding)).
6. A **person** approves what they saw, on the page, in a terminal or through an agent; or
   a policy installed beforehand allows it ([policy.md](policy.md)).
7. The **core** finds it again through its provider's `find`: the same key, the same
   fingerprint, its kind still on, every check asked again, and the approval matching what
   is there now.
8. The **core** writes the log, carries out one method of the closed list through the
   platform, writes the log again, and measures what was freed.

## Where each thing is declared

| What | Where | Held by |
|---|---|---|
| A kind: id, name, action, checks, words | its provider's `kinds` | `every_kind_asks_questions_there_are_and_each_has_its_answers`; `admit_one` |
| The methods an action allows | `Action::methods` (core) | `admit_one` refuses any other |
| A check, and the holdings it can find | its own code, once | its tests: it finds the holding, and a failure is unknown |
| How a holder tells its processes and reads its records | its file in `holders/` | `a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable` |
| Claims | `claims.rs` | its tests: a claim that can't be read holds everything |
| What a provider looked at | the `Source`s it adds | shown the same way on the page and in the CLI |
| The kinds that are off | `skip_kinds` in the settings | an id no kind has is an error that stops every removal |
| MCP clients | `CLIENTS` in `interfaces/mcp.rs` | |
| Asking the system | `platform/` | `the_system_is_asked_from_one_place` |
| Every holding, kind, check and source in all ten languages; no retired word | `lang/*.json` | `contract.rs`; `every_fact_has_its_words_on_the_page` |
| What every resource carries, whoever found it | | `every_provider_runs_on_one_machine_and_every_resource_carries_its_evidence` (`tests/providers.rs`) |
| The cases of the safety review | | `tests/safety.rs` |
| The checks asked and the answer agree | `evidence` | a test build stops when they don't |

## Words

One word for each thing, in code, documents and the page. The seven concepts first, then
the few words they need.

| Word | What it is | Not |
|---|---|---|
| **resource** | One thing one action frees, with a key and a fingerprint. `Resource`; on the page an "item" | thing, entry; an amount of memory |
| **kind** | A family of resources under one rule: its action, the checks it chooses, what is lost and how it comes back. `build-dir`, `sim-device`. The unit the user turns on and off | category, type |
| **provider** | Code that finds resources of its kinds from one source, and finds one again by its key. `Provider` | module, scanner, adapter |
| **check** | Code that looks at one thing and finds holdings, or says it couldn't look. It applies to every resource or to the kinds that choose it | question, rule, condition |
| **holding** | A reason to keep a resource, of one of four types: use, value, unknown, review | blocker, fact; a program's use of memory |
| **holder** | What sparekit knows of one program that uses resources: its processes, what it makes, how to read its records. `Holder`. It finds no holding | a running instance; a program that merely uses memory |
| **core** | Asks the checks, decides, acts. Finds no holding, knows no kind and no program | engine |
| **action** | What may be done with a kind's resources, from a closed list: `show`, `trash`, `vendor`, `stop`, `worktree` | method |
| **method** | What carries out an action, from a closed list: `trash`, `simctl-delete` | action |
| **answer** | What the core decided: `candidate`, `protected`, `missing`, `review` | verdict, status |
| **approval** | A person's yes to exactly what they were shown, or a policy installed beforehand | |
| **key** | What names a resource for good: a path, a UDID, a pid and start time | id |
| **fingerprint** | What must be the same when a resource is acted on as when it was shown | |
| **records** | What a program keeps of what it uses, which its holder reads into states | log |
| **state** | What a holder reads from records: "a session idle since 26 hours, working in folder X". It holds nothing by itself | holding |
| **claim** | Records in sparekit's own format, written by a program with no holder. It only keeps | lock |
| **source** | What a provider looked at in a scan | scope |
| **platform** | How the core looks and acts on each system (`platform/`) | |
| **interface** | How sparekit is talked to: the page, the CLI, the MCP server | link, connection |

## What keeps it safe

- **Only checks find holdings; only the core decides and acts.** No provider, holder or
  claim can say a resource is free.
- **Holdings only add.** Nothing takes away a holding a check found.
- **What wasn't looked at holds.** A check not asked, cut off, turned off or that couldn't
  look; records that can't be read; a claim that can't be read: each is an `unknown`
  holding on what it could name.
- **Checks that apply to every resource** can't be refused by any kind.
- **A check many kinds need is written once**, so a kind that forgets to write it can't
  leave a hole.
- **Only the core acts**, by one method of the closed list, after finding the resource
  again and matching the approval.
- **A new kind only shows.** Letting it act is one line, with the owner's word: that is
  where its checks are reviewed, recent use above all.
- **Turning a kind on offers more**, so it is saved only after a person says yes in a
  dialog of the system.
- **Nothing is loaded at run time.** Every provider, check and holder is compiled in: code
  from outside, in a program that deletes files, is a risk sparekit doesn't take. The one
  way in with no code is a claim, and a claim only keeps.
