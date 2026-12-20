# Proposal: processes through holders

**Status: a proposal, not approved.** Nothing here is built. It changes which code decides
whether a session may be stopped, so it needs the owner's word before any of it is
([design.md](design.md#safety-rules--every-module-keeps-them)). Written 2026-12-20.

## The question

On the disk, a holder says what it uses (worktrees, conversations, scratch folders) and the
core decides by one rule for every holder. Do processes work the same way?

In part. Every process already gets the four answers, nothing unknown is guessed, and the
look again comes before every stop. Holders are asked whether a process is an agent. But
what makes a session stoppable is written in the processes provider, for one holder.

## What is there today

`procs.rs` finds two kinds of things to stop:

- **Forgotten processes**: emulators, simulators, and dev servers, MCP servers and agents'
  shells whose starter has ended. Found by fixed lists (`RUNTIMES`, `DEV_TOOLS`,
  `OWN_SERVERS`, `DEV_SCRIPTS`).
- **Quiet sessions**: today only the Claude app's, by the rule the owner approved on
  2026-12-17 ([design.md](design.md#sessions-and-their-memory)).

The second is where it parts from the disk. `procs.rs` knows about Claude itself:

| In `procs.rs` | What it knows |
|---|---|
| `leftover` | Claude Code's shells, by `/.claude/shell-snapshots/` in their arguments |
| `sessions`, `agent_of` | the name `"Claude Code"`, and `hosts::ClaudeProc` as the only kind of session record |
| `conversation_saved` | where Claude keeps its conversations (`projects/<id>.jsonl`) |
| `asked_to_run` | the arguments of Claude Code's own `git`; that any agent but Claude Code is something it was asked to run |
| `keeps` | `status == "idle"`, `status_since`, and `entrypoint == "claude-desktop"` |

So another agent's sessions could become stoppable only by editing `procs.rs`, and the rule
`holders/mod.rs` states, that no text outside a holder's file names it, doesn't hold here.

## What isn't proposed

A holder doesn't say "this can be freed". In sparekit a holder never frees anything: it
says what it found, and the core decides (`architecture.md`, "A holder adds facts"). A file
that could say a process may be stopped would have to be trusted, which is why a claim can
only keep. This proposal keeps both: holders report facts about their processes, and one
rule in the processes provider decides for all of them.

## The proposal

### 1. A holder reports its sessions as facts

A new optional part of `Holder`, `sessions`, in place of `running` for the purpose of
stopping. For each session running now it gives:

| Fact | Values | Today, for Claude |
|---|---|---|
| process | pid and start time | the record's `pid`, `started` |
| state | `Working`, `Idle { since }`, `Unknown` | `status`, `status_since`; any other status is `Working` |
| comes back | `Yes`, `No`, `Unknown`: its conversation is where the agent reads it to go on | `conversation_saved` |
| reopened by | `App`, `Elsewhere`, `Unknown`: whether a message in its app starts it again | `entrypoint == "claude-desktop"` and open in the app |
| folder | where it works, or none | `cwd` |

`Unknown` keeps it, as an unreadable list of conversations keeps every worktree. A holder
with no `sessions` has every session shown and none offered, as Codex, Antigravity and the
command-line agents are today.

### 2. A holder tells its own children from what it was asked to run

A new optional part, `child`: given a process under one of its sessions, `Own` (its MCP
servers, Claude Code's own `git`), `Asked` (its shell tool's commands, another agent) or
`Unknown`. Without it, the rule that holds today for everything: what started more than
three minutes after the session counts as asked for, and a dev server always does. An `Own` answer
is never taken for a dev server: `leftover` decides that first, as now.

A holder may also name **its own leftovers**, processes of its that outlive it, as Claude
Code's shells do. That moves the `shell-snapshots` test into `holders/claude.rs`.

### 3. One rule, for every holder

`keeps` becomes the same for all: a session may be offered only when its state is
`Idle` for `session_quiet_hours`, nothing `Asked` (or `Unknown`) runs under it, it and
what it started use under 2% CPU, it comes back `Yes`, it is reopened by `App`, sparekit
doesn't run under it, and its folder isn't kept or claimed. That is today's rule, word for
word, with the Claude-only parts replaced by the facts above.

### 4. A new holder that reports sessions is the owner's call

Giving a holder `sessions` makes its sessions stoppable, which widens what is stopped. A
test lists the holders that have it (today Claude only) and fails when the list changes,
as the closed lists of actions and methods do: adding one is a visible change that needs
the owner's word, never a side effect of a new holder file.

## What stays as it is

- Only the page or the app stops a session, through the system dialog. `sparekit stop`
  and the MCP server refuse its id.
- SIGTERM, never a kill. The look again before the stop. None is ticked to begin with.
- Forgotten processes stay the provider's knowledge: dev servers and MCP servers are
  tools, not holders. An unknown program is still never listed.
- Nothing about which Claude sessions are offered changes. A test runs today's cases in
  `procs.rs` against the new code and expects the same answers.

## Steps, each its own commit

1. Move what `procs.rs` knows of Claude into `holders/claude.rs`, behind the parts above,
   with no change in behaviour: today's tests pass unchanged.
2. Make `keeps` read only those facts, and add the test of which holders report sessions.
3. Update `providers.md` (the holder table), `architecture.md` and `design.md`.
4. Separately: rename `memory::Holder`, the memory bar's grouping by program name, which
   decides nothing and only shares the word.

## Open questions for the owner

- Is a holder reporting `sessions` the right line for "the owner's word", or should each
  holder's sessions also stay off until a setting turns them on?
- Should the command-line agents that keep a record (if one is found later) be stoppable
  when opened in a terminal? Today the rule needs the app, because a terminal session
  doesn't start again by itself.
