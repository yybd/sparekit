# sparekit

Free disk space on a developer machine without losing work.

**Status: pre-alpha. Nothing works yet.** This repository holds the plan and an empty
Rust workspace.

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

## What v0 will do

Agent worktrees only. VMs and emulators come next. Caches are already handled well by
[Mole](https://github.com/tw93/Mole), so sparekit doesn't redo them.

- `sparekit scan` lists worktrees under the given roots, with size, branch, merged or not,
  uncommitted changes, and whether a process is using it. Output is a table or `--json`.
- `sparekit remove <id>…` removes only ids from the last scan, through `git worktree remove`
  (never `rm`, never `--force`), and logs what it removed.
- `sparekit-mcp` offers the same `scan`, `explain` and `remove` to coding agents over MCP.

The plan and the safety rules are in [docs/design.md](docs/design.md).

## Setup

```bash
brew bundle            # rustup
rustup default stable
cargo build
```

## License

MIT
