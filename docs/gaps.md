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
- **A check's declaration and who finds its holdings differ** (found writing their comments):
  nothing finds `proc_tests` (`proc_use`); `tree_build_recent` declares `recent`, which its
  provider never gives; `work` declares `wt_changes_stay` and `wt_session_stays` as values,
  while they are notes that keep nothing (as the owner's word on build folders asks);
  providers give `other_disk` and holdings of `open`, `keep`, `claims`, `here`, `off` and
  `inside` outside the check. Each comment says what the code does.
- **Paths no test runs**: an `open_unknown` a provider records, `other_disk`, `temp_unknown`,
  `procs_in_repo`, `procs_unknown_repo`, `wt_in_use_unknown`, `procs_unknown`,
  `release_files_unknown`, `tree_dirty_unknown`, `tree_procs_unknown`, `tree_no_head`,
  `kind_off` itself; for providers, a source absent or unreadable for worktrees, AI and
  scratch folders; a runtime whose simulator can't be read (`devices_unread`). Linux's
  platform file runs on macOS only through the made-up `/proc`.
- **A name that clashes with the model:** the type `Fact` for a holding, which notes share.
- **Which device a Simulator.app window shows isn't read**: an open Simulator.app holds
  every booted simulator, the fallback stage 2 allows.
- **A server a session shares over a Unix socket isn't seen**: only TCP connections tell
  that another program uses what runs under a session.
- **A folder's reach is gathered at the scan only**: right before a removal its provider
  looks at the folder again, but the resources found inside it aren't gathered again.

## In the interfaces

Where an interface doesn't yet do what [interface.md](interface.md) says.

- **The page says "Trash" on every system** (S5 of [systems.md](systems.md#the-shared-steps)):
  "Recycle Bin" waits for a system that has one. Kinds with no source here are not named.
- **The processes under a holder's sessions are counted by the session's program**: a
  holder known only by its app (the Claude desktop app) shows none in the modules view.
- **The app doesn't restore**, start at login or update itself.

## Cases not held yet

The cases of [model.md](model.md#13-cases-the-model-must-hold), and whether each holds
today. Each is a test in `crates/sparekit-core/tests/cases.rs`, ignored until its stage.

| Case | Today |
|---|---|
| A folder is removed and made again at the same path between the dry run and the approval | yes: the fingerprint names the folder itself (its volume, its number there, when it was made) |
| A process under a session is replaced, with the same number of processes | yes: the approval names every process the stop ends |
| Two sessions share one MCP server | yes over TCP: a server under a session that another program is connected to keeps it; a share over a Unix socket isn't seen |
| A kind is off, inside a resource of another kind | yes: what would remove it is kept, and says why (`reach_off`) |
| A holder's records can't be read, or changed format | yes for every holder with records |
| A folder and one inside it chosen together, or two resources sharing data | yes for a folder and one inside it: what is inside an offered resource isn't offered apart; two resources sharing data not checked |
| A removal cut off part way | yes: a removal and a stop each write their first line, synced, before they act |
| The first action reached what the person needed | no: there is no goal yet ([design.md](design.md)) |
| A file is open in a resource | yes on macOS and Linux |
| Something needed can't be read on this system | yes: a folder in a build folder that can't be read is unknown (`build_unread_unknown`) |
| A process's working folder is read but its open files can't be | yes: on Linux one of the user's processes read in part (but the system's own, by the owner's word of 21.12.2026), and on macOS an `lsof` that couldn't read a process, leave the "open in it" check unknown for every resource |
| A worktree holds a build folder of a kind that is off | yes: the worktree is kept, and names the folder and its kind |
| The system can't carry out the kind's method | yes: a review holding, shown, on both layouts |
| A process under a session whose role can't be told | yes: only a process told by name is its own, and any other keeps the session |
| Bringing back to a path something now holds | yes (`restore.rs`) |
