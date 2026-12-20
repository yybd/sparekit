# Where the code doesn't match the model yet

*English · [עברית](he/gaps.md)*

[model.md](model.md) says what sparekit is to be; the other pages describe it that way.
This page is the one list of where the code differs today. A line leaves when the code
follows; when the page is empty it goes. The order the lines are closed in is
[plan.md](plan.md).

## In the code

- **A check a kind chooses is looked at by its provider while it finds the resource**, and
  recorded there (`Look::Recorded`): only the core's checks on every resource are looked
  at by the core. A worktree's checks are looked at by its own evidence set
  (`evidence::of`). Recent use is written once, but several kinds' "recent" checks keep
  codes of their own (a scratch folder's, a worktree build folder's, a process's).
- **No check for a kind the user turned off**: the switch comes in stage 4.
- **Holders find holdings themselves.** A session's holdings are written in the processes
  provider (`procs.rs`), for Claude Code alone; the worktrees provider tells a Claude Code
  worktree by `.claude/worktrees` (`discover.rs`), and the worktree kind asks Claude's
  records as questions of its own.
- **Agents with no records have no holder**: their names are in `holders.rs` as programs.
- **"Can't be done here"** (`not_here`, `no_trash`) is kept as `missing`, not `review`;
  "frees too little" and "another disk" already give `review`.
- **There is no list of retired kind ids.**
- **The platform doesn't answer per method.** It has `can_change` (every action or none)
  and `ONLY_KINDS` (a whole kind), and whether there is a trash folder; it doesn't say
  whether it can stop a process or bring something back.
- **No test holds the documentation form**, and the modules' comments don't follow it yet.
- **There is no switch per kind**: only `skip`, for whole parts of the scan.
- **`worktree-builds` is a provider of its own**, though its source is the worktrees
  provider's: git.
- **Names that clash with the model:** the type `Fact` for a holding, which notes share;
  the report's `holders` field, which lists every process in a folder; `memory::Holder` for
  a program's share of memory; `held` for sparekit's own trash.
- **Which device a Simulator.app window shows isn't read**: an open Simulator.app holds
  every booted simulator, the fallback stage 2 allows.
- **A server a session shares over a Unix socket isn't seen**: only TCP connections tell
  that another program uses what runs under a session.
- **A folder's reach is gathered at the scan only**: right before a removal its provider
  looks at the folder again, but the resources found inside it aren't gathered again.

## In the interfaces

Where an interface doesn't yet do what [interface.md](interface.md) says.

- **"Couldn't check" and "yours to decide" aren't told apart everywhere**: what can't be
  done here is shown as couldn't check.
- **No interface names kinds that are off**, and the Rules screen has no switch per kind:
  there is no `skip_kinds` yet.
- **What can't come back isn't a part of its own**: a kind says what it loses and how it
  comes back.
- **The report's names are the old ones**: `blockers` and `facts` for holdings, `holders`
  for who works in a folder; a holding doesn't carry its type, and a resource doesn't say
  whether it frees disk or memory.
- **The page says "Trash" on every system** (S5 of [systems.md](systems.md#the-shared-steps)).
- **The states of a screen and the three interfaces saying the same** are not held by a
  test, and the table of states in interface.md was not checked against the page line by
  line.
- **There is no modules view**: the Rules screen has a row for each kind and the sources,
  not the checks, the holders or the platform; the report carries the sources, not how
  each holder's records read or what each check answered; there is no `sparekit modules`.
- **The app doesn't restore**, start at login or update itself.

## Cases not held yet

The cases of [model.md](model.md#13-cases-the-model-must-hold), and whether each holds
today. Each is a test in `crates/sparekit-core/tests/cases.rs`, ignored until its stage.

| Case | Today |
|---|---|
| A folder is removed and made again at the same path between the dry run and the approval | yes: the fingerprint names the folder itself (its volume, its number there, when it was made) |
| A process under a session is replaced, with the same number of processes | yes: the approval names every process the stop ends |
| Two sessions share one MCP server | yes over TCP: a server under a session that another program is connected to keeps it; a share over a Unix socket isn't seen |
| A kind is off, inside a resource of another kind | no: there is no switch per kind yet |
| A holder's records can't be read, or changed format | yes for Claude Code and the Claude app |
| A folder and one inside it chosen together, or two resources sharing data | yes for a folder and one inside it: what is inside an offered resource isn't offered apart; two resources sharing data not checked |
| A removal cut off part way | yes: a removal and a stop each write their first line, synced, before they act |
| The first action reached what the person needed | no: there is no goal yet ([design.md](design.md)) |
| A file is open in a resource | yes on macOS and Linux |
| Something needed can't be read on this system | yes: a folder in a build folder that can't be read is unknown (`build_unread_unknown`) |
| A process's working folder is read but its open files can't be | yes: on Linux one of the user's processes read in part, and on macOS an `lsof` that couldn't read a process, leave the "open in it" check unknown for every resource |
| A worktree holds a build folder of a kind that is off | no: there is no switch per kind yet |
| The system can't carry out the kind's method | in part: `no_trash`, `not_here` give missing |
| A process under a session whose role can't be told | yes: only a process told by name is its own, and any other keeps the session |
| Bringing back to a path something now holds | yes (`restore.rs`) |
