# Where the code doesn't match the model yet

*English · [עברית](he/gaps.md)*

[model.md](model.md) says what sparekit is to be; the other pages describe it that way.
This page is the one list of where the code differs today. A line leaves when the code
follows; when the page is empty it goes. The order the lines are closed in is
[plan.md](plan.md).

## In the code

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

## In the interfaces

Where an interface doesn't yet do what [interface.md](interface.md) says.

- **The dialog doesn't list what a stop ends.** It names the session; the processes under
  it are gathered again at the stop and not shown.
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
| A folder is removed and made again at the same path between the dry run and the approval | no: an item's fingerprint is its last use |
| A process under a session is replaced, with the same number of processes | no: the approval names the session only |
| Two sessions share one MCP server | not checked |
| A kind is off, inside a resource of another kind | no: there is no switch per kind yet |
| A holder's records can't be read, or changed format | yes for Claude Code and the Claude app |
| A folder and one inside it chosen together, or two resources sharing data | yes for a folder and one inside it: what is inside an offered resource isn't offered apart; two resources sharing data not checked |
| A removal cut off part way | yes for removal; a stop has no first line |
| The first action reached what the person needed | no: there is no goal yet ([design.md](design.md)) |
| A file is open in a resource | yes on macOS and Linux |
| Something needed can't be read on this system | in part: when nothing can be read; a folder in a build folder that can't be read is told as a repo inside it (review), not unknown |
| A process's working folder is read but its open files can't be | no on Linux: the open files are skipped without a word (`procfs.rs`) |
| A worktree holds a build folder of a kind that is off | no: there is no switch per kind yet |
| The system can't carry out the kind's method | in part: `no_trash`, `not_here` give missing |
| A process under a session whose role can't be told | no: the three-minute rule |
| Bringing back to a path something now holds | yes (`restore.rs`) |
