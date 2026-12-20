# Architecture

*English · [עברית](he/architecture.md)*

How sparekit is built, and where each rule lives. What a resource, a kind, a holding, a
holder and the core are is in [model.md](model.md); this page doesn't define them again.
The safety rules are in [design.md](design.md#safety-rules--every-module-keeps-them). Every
format is in [providers.md](providers.md); adding one, step by step, is in
[adding.md](adding.md).

## The rule

**Everything outside the core can only add holdings. The core gathers them, decides, and
is the only part that removes.**

A provider, the general holder, a holder or a claim can make sparekit keep more. None of
them can let a resource go, and none of them removes.

## The parts

```
 interfaces     the page            the CLI              the MCP server
                    \                  |                     /
                     ask for a scan, show it, ask a person, ask to remove
                                       |
 core       closed lists · general checks · gather · decide · remove
             ^                ^                 ^                  |
             | resources and  | holdings of     | holdings of      | only the core
             | their kinds'   | every resource  | what they name   | removes
             | own checks     |                 |                  v
 providers                general holder     holders            the disk, the processes
 worktrees · caches ·     a file open ·      Claude Code ·      (by a method of the
 AI · scratch · devices · always keep ·      the Claude app ·   closed list)
 worktree builds ·        claims             Codex · Cursor …
 processes
```

### The core

[model.md](model.md#4-the-core) says what it does. Where it is:

- **The closed lists.** The actions (`Action`, `provider.rs`) and the methods that carry
  them out (`Method`, `model.rs`). Each action allows only its own methods:

  | Action | Methods |
  |---|---|
  | `show` | none: shown, never offered |
  | `trash` | `trash` |
  | `vendor` | `simctl-delete`, `simctl-runtime-delete`, `rustup-uninstall` |
  | `stop` | `terminate`, `simctl-shutdown` |
  | `worktree` | `worktree`: copy out the ignored files git doesn't keep, write the intent, `git worktree remove`, check what happened |

  Adding to either list needs the owner's word.
- **The general checks**: one implementation each, run for every kind that chose it
  ([model.md](model.md#general-checks)).
- **Gathering and deciding** (`evidence`): one function builds the evidence set of every
  resource and decides on it. It knows no kind and no program.
- **Removing** (`remove.rs`; by a policy approved beforehand, `policy.rs`): the look
  again, the approval matched against what is there now, the method, the log, and what was
  freed.

### Providers

One file each, in `provider::ALL`, in the order they run: worktrees (first: others read
what it found), caches and build output, AI models and agents' data, agents' scratch
folders, devices and VMs, worktrees' build folders, and processes. Each declares its kinds
and finds resources of them; the format is in [providers.md](providers.md#a-provider).

**A provider runs only the checks its kind alone needs**, in its own code. It doesn't run
the general checks, doesn't apply the general holder or any holder, decides nothing and
removes nothing.

### The general holder

One file: the holdings that apply to every resource
([model.md](model.md#32-the-general-holder)), and what each state a holder reports means
("an open conversation holds the folder it works in"). It is the core that applies it; no
kind can refuse it. A change to it needs the owner's word, and a test fails when it changes.

### Holders

One file each in `holders/`, in `holders::ALL`: one for each place where something keeps
records of what it uses ([model.md](model.md#33-holders)). A holder reads its records and
reports states; the core applies them, with the general holder's meanings, to every
resource they name, in every provider. The format is in
[providers.md](providers.md#a-holder).

### Claims

A file a tool writes, with no code in sparekit, naming paths it uses (`claims.rs`). The
general holder applies it: what a claim names is held by the tool that wrote it. The format
is in [providers.md](providers.md#a-claim).

### Interfaces

How sparekit is talked to: the page (`web.rs`, `page.html`), the CLI (the `sparekit`
crate) and the MCP server (the `sparekit-mcp` crate). Which MCP clients there are, and how
each is connected, is in `interfaces/mcp.rs`. That a program is an MCP client says nothing
about whether it has a holder, and the other way round.

### The platform

Every question asked of the system is in `platform/`: no other file names a system, calls
one or runs one of its programs. It answers; it decides nothing. Today it answers for
macOS; the plan for Linux and Windows is in [systems.md](systems.md).

## One structure for every resource

Every resource is a `Resource` (`model.rs`), whoever found it: its id, kind, name and key,
its place on the disk or its memory, its holdings and the facts shown beside them, its
evidence set, its method and its answer. What only one kind has is in a part of its own:
`worktree` (its git and its sessions) or `session` (an agent's running session).

- **`key`** names it for good: a path, a simulator's UDID, a process's pid and start time.
- **`id`** is a short hash of its kind and key.
- **`fingerprint`** is what must be unchanged when it is looked at again before removal.

The report (version 5) lists resources by what is done with them: worktrees, other
resources on the disk, processes and sessions, all of the one structure.

## One resource, from finding to removal

1. A **provider** finds it, of a kind it declared, with the facts it found and a source
   for every place it looked.
2. The **core** admits it. A kind not declared, or a method its action doesn't allow,
   makes it shown only. A kind turned off in the settings is dropped before the report.
3. The **provider** runs its kind's own checks; the **core** runs the general checks the
   kind chose.
4. Each **holder** reads its records; the **core** applies the states they report to every
   resource they name, with the general holder's meanings.
5. The **core** checks the general holder's holdings that apply to it.
6. The **core** builds the evidence set: every check, who ran it, whether it was read, and
   what it found. What couldn't be read is a holding of type unknown.
7. The **core** decides: a `candidate` only with no holding of any type; otherwise the
   strongest answer ([model.md](model.md#2-holding)).
8. A **person** approves what they saw, on the page, in a terminal or through an agent; or
   a policy approved beforehand allows it ([policy.md](policy.md)).
9. The **core** looks again through the provider's `find`: the same key, the same
   fingerprint, its kind still on, every holding gathered again, and the approval matching
   what is there now.
10. The **core** writes the log, carries out one method of the closed list, and measures
    what was freed.

## Where each thing is declared

| What | Where | Held by |
|---|---|---|
| A kind: id, name, action, checks, words | the provider's `kinds` | `every_kind_asks_questions_there_are_and_each_has_its_answers`; `admit_one` |
| The methods an action allows | `Action::methods` (core) | `admit_one` refuses any other |
| The general checks | the core | each its own tests, once, in the core |
| The holdings of every resource, and what holders' states mean | the general holder's file | a test that fails when it changes |
| The facts that answer a kind's own checks | the provider's `answers` | a test build stops on a fact its provider didn't declare |
| What a provider looked at | the `Source`s it adds | shown the same way on the page and in the CLI |
| How a holder tells its processes and reads its records | its file in `holders/` | `a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable` |
| Claims | `claims.rs` | its tests: a claim that can't be read holds everything |
| The kinds turned off | `skip_kinds` in the settings | an id no kind has is an error that stops every removal |
| MCP clients | `CLIENTS` in `interfaces/mcp.rs` | |
| Asking the system | `platform/` | `the_system_is_asked_from_one_place` |
| Every fact, kind, check and source in all ten languages; no retired word | `lang/*.json` | `contract.rs`; `every_fact_has_its_words_on_the_page` |
| What every resource carries, whoever found it | | `every_provider_runs_on_one_machine_and_every_resource_carries_its_evidence` (`tests/providers.rs`) |
| The cases of the safety review | | `tests/safety.rs` |
| The evidence set and the answer agree | `evidence` | a test build stops when they don't |

## Words

One word for each thing, in code, documents and the page. The model's words mean what
[model.md](model.md) says; the rest are defined here.

| Word | What it is | Not |
|---|---|---|
| **resource** | One thing one action frees, with a key that names it for good. `Resource`; on the page an "item" | thing, entry; an amount of memory in the RAM |
| **kind** | A declaration: a family of resources under the same rules, with its action and its checks. `build-dir`, `sim-device`. The unit the user turns on and off | category, type |
| **resource provider** | Code that finds resources of the kinds it declares, runs their own checks, and finds one again. `Provider`; "provider" for short | module, scanner, source |
| **holding** | Any reason to keep a resource, of one of four types: use, value, unknown, review | blocker, condition; a program's use of memory |
| **general holder** | The holdings of every resource, and what holders' states mean | the core |
| **holder** | A file that reads the records of whatever uses resources, and says which resources they hold. `Holder` | adapter; a running instance; a program that merely uses memory |
| **claim** | A file a tool writes, naming paths it uses. The general holder applies it | lock; a holder |
| **check** | One thing looked at on a resource before an action, by an id: `recent`, `changes` | question, rule |
| **general check** | A check the core runs, that a kind chooses with its parameters | |
| **own check** | A check only one kind needs, run by its provider | |
| **fact** | One sentence as data: a code and its values. A fact may be a holding, or only shown | reason, message |
| **evidence set** | Every check of one resource, who ran it, whether it was read, and what it found | |
| **answer** | What the core decided: `candidate`, `protected`, `missing`, `review` (`outcome`) | verdict, status |
| **core** | Gathers, decides, removes. Declares no holding, knows no kind and no program | engine |
| **action** | What may be done with a kind: `show`, `trash`, `vendor`, `stop`, `worktree` | method |
| **method** | What carries out an action: `trash`, `simctl-delete` | action |
| **source** | What a provider looked at in a scan | scope |
| **interface** | How sparekit is talked to: the page, the CLI, the MCP server | link, connection |
| **program** | Anything running, as the page names it, with a holder or not | holder |

## What keeps it safe

- **Holdings only add.** No provider, holder or claim can take away a holding another
  found, or say a resource is free.
- **What wasn't read holds.** A check that couldn't be read, a holder's records that
  couldn't be read, a claim that couldn't be read, a fact its provider didn't declare: each
  keeps what it could name.
- **The general holder applies to every resource**, whatever its kind; changing it needs
  the owner's word.
- **A check many kinds need is written once**, in the core, so a provider that forgets it
  can't leave a hole.
- **Only the core removes**, by a method of the closed list, after a look again and a
  person's approval.
- **A new kind starts as `show`.** Moving it to removing is one line, with the owner's
  word: that is where its checks are reviewed, recent use above all.
- **Turning a kind on offers more**, so it is saved only after a person says yes in a
  dialog of the system.
- **Nothing is loaded at run time.** Every provider, check and holder is compiled in: code
  from outside, in a program that deletes files, is a risk sparekit doesn't take. The one
  way in with no code is a claim, and a claim can only keep.
