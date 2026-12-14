# Design

## Shape

One tool, built from modules. Each module knows one kind of item: how to find it, how to
classify it, how to explain it, and how to remove it safely. A shared core keeps the
deletion log, the last scan and a lock, and every surface sits on top of that core.

```
 sparekit (CLI, --json)    sparekit-mcp (MCP, stdio)    [later: macOS app over a C interface]
            \                       |                       /
             +----------- sparekit-core (Rust) -----------+
                       modules · scan · log · lock
```

State lives in `~/Library/Application Support/sparekit/`: `last-scan.json`, `log.jsonl`
and `lock`.

## Modules, in order

1. **Agent worktrees** (v0): `<repo>/.claude/worktrees/*`, `~/.cursor/worktrees`,
   `~/.codex/worktrees`, and any worktree that `git worktree list` reports under a scan root.
2. **VMs and emulators** (next): Docker.raw, Colima and Lima, Android AVDs and system
   images, simulator runtimes. These are the largest items that general cleaners only flag.
3. Caches and build artifacts: not planned. Mole covers them. A module might call Mole
   when it is installed.

## Classifying a worktree

| Field | How |
|---|---|
| size | Allocated blocks. The report says that hard-linked and cloned blocks are counted more than once. |
| branch | `git worktree list --porcelain` |
| merged | `git rev-list --count <default>..HEAD` is 0. Squash merges are caught with `git cherry`. |
| dirty | `git status --porcelain` is not empty |
| in use | A process's working directory is inside the worktree (`lsof -d cwd`) |
| held by a session | Host-specific. See "Open questions". |
| locked | `git worktree list` says `locked` |

## Safety rules — every module keeps them

1. **Remove only ids from the last scan.** An agent can't pass a path.
2. **Recheck right before removing.** The item must still be clean, still not in use, and
   unchanged since the scan.
3. **Use the owner's own tool to remove.** `git worktree remove` without `--force`, so git
   refuses anything it would lose. For other modules: Trash, or the vendor's command.
4. **Skip what is in use, dirty or locked.** Report it and say why.
5. **One removal at a time** across the CLI, the MCP and the app. That's what the lock is for.
6. **Log everything, and report freed space as measured** (free space before and after),
   not as the sum of `du`.
7. **MCP:** ask for confirmation through elicitation when the client supports it.

## Open questions

- **Sessions that hold a worktree.** On the test Mac, 16 clean worktrees belonged to open
  Claude Code sessions. Removing them would have broken those sessions. Only the host knows
  this. Is there a stable file or API to read it from? Until there is: treat any worktree
  touched in the last N days as held, and say so.
- Default scan roots: `~/Developer`, `~/Projects`, `~/code`, or only what the user passes?
- Restore: a removed worktree can be recreated from its branch (`git worktree add`), but
  its build folders can't. Is a restore command worth having, or only the log?
