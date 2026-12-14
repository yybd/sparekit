# sparekit

Free disk space on a developer machine without losing work.

**Status: v0, pre-alpha.** `scan`, `explain` and `remove` work for agent worktrees, on
macOS. Run `scan` and `remove --dry-run` before you trust it with a real `remove`.

## Why

Coding agents (Claude Code, Cursor, Codex) open a git worktree per task. Git shares
history between worktrees, but not untracked build folders: every worktree grows its
own `node_modules`, `target/`, `.build/` and `.venv/`. On one Mac they came to 263 GB
across 62 worktrees. That was more than every cache on the machine put together.

General cleaners find these folders. They don't know which worktree is merged, which one
holds uncommitted work, and which one an open agent session is still using. On that Mac:

| Group | Worktrees | Size | Safe to remove? |
|---|---|---|---|
| Clean, merged into the default branch | 47 | 160 GB | Yes |
| Clean, with commits not merged (branch kept) | 3 | 17 GB | Yes, `git worktree remove` keeps the branch |
| Uncommitted changes | 5 | 30 GB | No, the owner decides |
| A process is working inside it | 5 | 56 GB | No |

Removing 34 of the safe ones raised free space from 29 GB to 85 GB. `du` had said 131 GB,
because hard links (pnpm) and APFS clones are counted more than once. sparekit measures
free space before and after, and reports that.

## What v0 does

Agent worktrees only. VMs and emulators come next. Caches are already handled well by
[Mole](https://github.com/tw93/Mole), so sparekit doesn't redo them.

- `sparekit scan [roots…]` lists worktrees under the given roots, with size, branch, merged
  or not (squash merges included), uncommitted changes, whether a process is working in
  it, whether an open agent session holds it, and whether git has it locked. Output is a
  table or `--json`. It removes nothing.
- `sparekit explain <id>` says in plain words why a worktree is or isn't safe to remove.
- `sparekit remove <id>… [--dry-run]` removes only ids from the last scan. It rechecks
  each one right before removing it, uses `git worktree remove` (never `rm`, never
  `--force`), logs what it did, and reports the free space it measured.
- `sparekit-mcp` offers the same `scan`, `explain` and `remove` to coding agents over MCP.

The plan and the safety rules are in [docs/design.md](docs/design.md).

## Using it

```bash
sparekit scan                    # ~/Developer, ~/Projects, ~/code, ~/src, if they exist
sparekit scan ~/work --json
sparekit explain 1a2b3c4
sparekit remove 1a2b3c4 5d6e7f8 --dry-run
```

The MCP server speaks stdio. For Claude Code:

```bash
claude mcp add sparekit -- /path/to/sparekit-mcp
```

State (the last scan, the removal log, the lock) lives in
`~/Library/Application Support/sparekit/`, or wherever `SPAREKIT_STATE_DIR` points.

## Setup

```bash
brew bundle            # rustup
rustup default stable
cargo build --release   # target/release/sparekit and sparekit-mcp
cargo test              # every test builds its own throwaway repos in a temp dir
```

## License

MIT
