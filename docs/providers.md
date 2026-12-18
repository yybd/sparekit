# Providers, agents and claims

> The shape of the whole and the words are in [architecture.md](architecture.md), which is
> current. This page predates holders, interfaces, actions and declared answers, and is
> rewritten as stage 3 ends.

How sparekit is extended, and what an extension can't do. The code is
`crates/sparekit-core/src/provider.rs`, `agents/` and `claims.rs`.

```
   CLI      MCP      app
      \      |      /
       the scan report (version 3)
             |
   engine: safety rules · verdict · asking · removing · log and restore
             |
   +---------+-------------+---------------+------------+
 providers      agents         claims          platform
 a file a       a file an      a file a tool   every question
 family         agent          writes          asked of macOS
```

## The rule under all of it

**What is added outside the engine can make sparekit know more. Only the engine
decides, and only the engine removes.** A provider hands back items with facts. An
agent's file hands back what its records say. A claim says "keep". None of them carries
out a removal, and none can say "this is free".

## Resource providers

One for each family of things that take disk space, listed in `provider::ALL`.

| Field | What it says |
|---|---|
| `id` | Its name |
| `kinds` | Every kind of item it may find. Each is explained in `items::KINDS` |
| `needs` | Whose results it reads: `worktrees`, or another provider. It runs after them, and not at all when one of them is off |
| `on` | The part of the scan the user can turn off |
| `removes` | False: everything it finds is shown and nothing is removed |
| `discover` | What it finds, with the folder to measure |
| `find` | One item as it is now, for the recheck before a removal |

What the engine holds every provider to, whatever its code says:

- **A kind it didn't declare is shown, never removed.**
- **A new provider starts with `removes: false`.** Moving it to removing is a change
  of its own, with the owner's word.
- How something is removed is one of the engine's closed list (`Method`). A provider
  names one. It never runs it.
- After every provider come the engine's passes: the user's "always keep", claims
  from outside, sizes, what removing really frees, and the recheck before removing.

### Against the two hard cases

The interface was written against the two families that are hardest to fit, not the
easiest.

**Worktrees** are not a provider yet. A worktree is a structure of its own (branch,
commits, sessions, copies of ignored files), and its removal is a transaction: copy out,
write the intent, `git worktree remove`, check what happened. That stays the engine's.
Making worktrees a provider means `Item` and `Worktree` become one structure, which waits
until the interface has held through other families (see "What waits").

**Build folders of worktrees** are the case that needs another's result. They read
what the engine concluded about each worktree (who holds it, since when, what couldn't
be read) and nothing of how it got there. So the provider says `needs: ["worktrees"]`,
and the engine gives it the judged worktrees. It doesn't run when worktrees aren't
judged.

What the interface doesn't express yet, and what was done instead:

| Need | Today |
|---|---|
| Cheap facts first, costly checks only for what would otherwise go | Inside each provider (`classify` reads build folders only when nothing else keeps the worktree) |
| A recheck that compares old and new | The engine compares fingerprints. A provider's `find` gets the old item |
| A list of required checks for each kind, each with its own read state | Not yet. That is the evidence set (below) |

## Agents

What sparekit knows about a coding agent is one file in `agents/` and a line in
`agents::ALL`. Every part is optional: the programs it runs as, its app's names, where
it makes worktrees, how its list of conversations is read, and how sparekit's MCP server
is connected to it.

**An agent's file says what it found, never what it means:**

- `Absent`: it keeps no list on this machine.
- `Unreadable`: a list is there and wasn't read. Every worktree stays.
- `Read`: how many conversations, how many open, and the folder each open one works in.

That an open conversation holds its folder, and that an unread list keeps everything,
are the engine's rules, the same for every agent. Texts in the ten languages take the
agent's name (`{agent}`), so another agent adds no text. A test every agent with a list
must pass: a list that isn't there is absent, and a broken one is unreadable, never an
empty list that was read.

**Where knowing an agent frees something** is the engine's, by name, in `design.md`.
Another such place needs the owner's word.

## Claims from outside

A tool sparekit doesn't know (a private agent, a nightly script, a company's own tool)
says it is using a folder by writing a file into `claims/` in sparekit's state folder
(`~/Library/Application Support/sparekit/claims/`):

```json
{ "v": 1, "by": "my-agent", "paths": ["/abs/path/to/folder"], "until": 1767000000 }
```

- Everything at, under or holding a claimed path stays, with `by` as the reason.
- **A claim can only keep.** Nothing in the file can say a folder is free, so nobody has
  to be trusted to write one. The worst a wrong claim does is keep something that could
  have gone.
- `until` (unix seconds) is optional. A claim without it holds until its file is removed.
  One whose time has passed is ignored.
- A claim that can't be read (not JSON, another version, no `by`, a path that isn't
  whole) may name anything: while it is there nothing with a place on disk is offered,
  and the scan names the file.
- A claim written after the scan stops the removal at the recheck.
- Only `*.json` files are read: a note beside them is not a claim.

## The platform

Every question asked of the system (`ps`, `lsof`, `plutil`, `tmutil`, the alert, free
space, the machine's id, a process's memory) is in `platform.rs`. Three more files speak
to the system directly, each a whole task that is the system's own: `list` and `size`
(what a folder takes on disk), `memory`, and `trash`. A test fails when another file runs
one of the system's programs. A tool that belongs to someone else (`git`, `xcrun simctl`,
`rustup`) is run by the code that knows it. Nothing is generalised: a second system is a
second file of the same questions, written when there is one.

## The evidence set of a worktree

Before a worktree may go, a fixed list of questions is asked (`evidence.rs`): uncommitted
changes, programs working in it, running Claude Code sessions, the desktop app's sessions,
each agent's open conversations, claims, your "always keep", recent work, git (commits on
no branch, a lock), and the files removing it would lose. Each one records where its answer
came from and whether that source was read: `read`, `absent`, `off` (not looked at here,
by settings), `skipped` (not needed: something else already keeps it) or `unread`.

- **It may go only when every question was read and found nothing.** The verdict and the
  set have to agree; a test build stops when they don't.
- Every session that holds it is in the set, not only the one that worked last.
- Every reason it stays belongs to one question. One that belongs to none is a question
  of its own (`other`) and keeps it.
- The page shows the whole set under "What was checked", and `sparekit explain` lists it.

## What waits

| What | Waits for |
|---|---|
| **An action and an evidence set for every kind.** A provider declares for each kind what it offers: show only, remove (to the Trash, by the vendor's tool, or the worktree transaction) or stop. The engine sets a floor of questions for each action, and the provider may add to it, never take from it. Show only has no questions and nothing of it can be removed. Moving a kind from showing to removing is one line in a declaration, and needs the owner's word. The support matrix is built from the declarations | The owner's word |
| **What a provider looked at, in one shape.** Today `DeviceScope` has fields for each provider, read by code of its own in `scan` and the page: a new provider adds fields there. Each provider will return its sources (name, path, state, counts) and the page will show them all the same way | Stage 3 |
| **A provider's words with the provider.** The English of every reason is in one central function and every kind in one central list; the ten languages' keys will be prefixed by provider | Stage 3 |
| **Claude in the agent format.** It has three things the format has no place for: a registry of the worktrees its sessions hold, the sessions running now, and scratch folders. They will be optional parts of every agent's file, so another agent with any of them is a file too | Stage 3 |
| **A contract test kit** every provider and every agent has to pass, like the one every conversation list passes today | Stage 3 |
| Worktrees as a provider, and one structure for items and worktrees | The interface holding through the families above |
| Docs for contributors and a support matrix built from the code | A first contributor |
| A second platform | A machine that needs it |
