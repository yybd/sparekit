# sparekit: disk and memory cleanup for developers

Free disk space and memory on your Mac without losing work. sparekit is made for developers,
above all those who work with coding agents (Claude Code, Codex, Cursor): it finds the
worktrees, build folders, simulators, old tool versions, AI models and sessions they leave
behind. It doesn't look for photos, downloads or other everyday files.

**Status: pre-alpha, macOS only.** `scan`, `explain`, `remove`, `stop` and `restore` work for agent
worktrees, iOS simulators and runtimes, Android emulators and system images, Xcode's
DerivedData and device support, build folders of idle repos and worktrees, old tool versions, downloaded
AI models and forgotten processes. VMs, package caches, Xcode archives and agents' conversations
are measured and shown, never removed. Run `scan` and `remove --dry-run` before you trust it with a real `remove`.

## The motto: nothing hidden

sparekit shows you what it searched, what it would delete, and what deleting it costs,
before it deletes anything:

- **What it searched:** every scan lists the folders it walked, the agent folders, and the
  records it read to tell which worktrees an open session holds (the Claude desktop app's
  worktree registry, running Claude Code sessions, Codex's, Antigravity's and Cursor's lists of conversations).
- **What it deletes:** each worktree is broken down into its parts (`node_modules`,
  `target`, `.venv`, the checked-out files…) with the size of each.
- **What it costs:** how each part comes back (a download, a rebuild) and what stays (the
  branch and every commit). Git-ignored files that aren't build output, such as a `.env`,
  are listed by name and copied out before removal; when they're too large to copy
  (over 100 MB), the worktree is kept.
- **You confirm it yourself:** the CLI asks before removing; the MCP server asks you
  through the client's dialog, or a system dialog the agent can't answer.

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
because hard links (pnpm) and APFS clones are counted more than once. So the scan shows,
beside each size, the least that removing it really frees. And sparekit measures
free space before and after, and reports that.

## What it does

Agent worktrees, simulators and emulators, build output, and VMs. Package caches are shown
with their tool's own clean command; general cleaners such as
[Mole](https://github.com/tw93/Mole) handle the rest of `~/Library/Caches`.

- `sparekit scan [roots…]` lists worktrees under the given roots, with size, branch, merged
  or not (squash merges included), uncommitted changes, whether a process is working in
  it, whether an open agent session holds it, and whether git has it locked. It also lists:
  - **iOS simulators**, with the apps installed in each, kept while running or used in the
    last 7 days;
  - **simulator runtimes**, kept while a simulator on them runs or has apps;
  - **Android emulators**, kept while running or recently used;
  - **Android system images**, kept while an emulator boots from them;
  - **VMs** (Colima, Lima, Docker Desktop, OrbStack, Podman, Parallels, UTM), shown and never removed;
  - **build folders** (`node_modules`, `target`, `.build`, `.venv`…) of repos nobody worked
    on in the last 30 days, if git ignores them and tracks nothing in them (the others are
    listed with their size and kept). One that holds a finished package, such as a `.dmg`,
    `.pkg` or `.aab`, is kept, and the package is named;
  - **build folders inside worktrees that stay**: a worktree with uncommitted work or an open
    session is kept, but its `target` or `node_modules` can go to the Trash once nobody has
    worked there, and the session has been quiet, for 7 days. The worktree itself isn't touched;
  - **Xcode DerivedData** per project, kept for 7 days after it was last built, and **device
    support** files, the newest of each platform kept;
  - **tools' caches** (Homebrew, npm, pnpm, pip, uv, Go, Gradle, Cargo, Maven, SwiftPM,
    JetBrains and more), shown with the tool's own clean command, never removed;
  - **old tool versions** that no project found needs: Android NDKs, platforms and build
    tools, Gradle distributions, Rust toolchains, Node versions (nvm, fnm), Playwright
    browsers and Claude Code itself;
  - **Xcode archives, Python versions and iPhone backups**, shown and never removed;
  - **AI models** (Hugging Face, LM Studio, Whisper), kept while a program has them open or
    for 7 days after their last use; **agents' conversations and data** are shown, never removed;
  - **forgotten processes**: emulators, simulators, and dev or MCP servers still running
    after whatever started them ended, with the memory each takes.

  Output is a table or `--json` (`--no-devices`, `--no-caches`, `--no-ai`, `--no-processes` to skip those). It removes nothing.
- `sparekit explain <id>` says in plain words why a worktree is or isn't safe to remove,
  and what removing it would delete, keep and cost.
- `sparekit remove <id>… [--dry-run]` removes only ids from the last scan. It
  rechecks each one, shows what it would delete and cost, and asks. Then it uses the
  owner's own way: `git worktree remove` (never `rm`, never `--force`), `xcrun simctl delete`
  for simulators and runtimes, and the Trash for Android emulators and images, build folders,
  DerivedData and device support. It logs what
  it did, and reports the free space it measured. Without a terminal there is no one to ask, and it refuses: a person answers in the terminal, in the app or on the page.
- `sparekit stop <id>… [--dry-run]` stops forgotten processes from the last scan. It
  checks again that each is the same process and still idle, shows what it is, and asks. A
  process is asked to end, never killed. Full command lines are never saved or shown.
  An agent session isn't one of them: a quiet session of the Claude app can be stopped only by
  you, in the app or on the page, and goes on when you write to it again.
- `sparekit restore [id…]` puts back what sparekit removed; with no id it lists what can
  come back. A worktree comes back from its branch with the git-ignored files sparekit
  copied out (its build folders don't); Android emulators and images come back from the
  Trash while they're still in it. Simulators and runtimes deleted with simctl can't.
- `sparekit run-policy [--dry-run]` is for a machine no one sits at (a build server, a CI
  runner). It removes, without asking, what a policy approved beforehand allows: only what
  a scan would offer a person, only build output, caches, Xcode's build data and agents'
  scratch folders, under the policy's folders, up to its cap. The policy counts only as a
  file root owns, so installing it takes the administrator's password. See
  [docs/policy.md](docs/policy.md).
- `sparekit serve` opens a live page of the latest scan on 127.0.0.1, rescanned every
  5 minutes, in ten languages (switch on the page). It opens on what can go, of every
  kind in one list, with a tick for each; below it, one line for each reason the rest stays,
  and what would free it. Memory and processes, the history and the rules are screens of
  their own. Its buttons remove, stop and bring back,
  each after a dialog of the system shows what was checked again and you say yes there. Over
  SSH, where no dialog can be shown, the page gives you the commands instead.
- `sparekit-mcp` offers the same `scan`, `explain`, `remove`, `stop` and `restore` to coding agents over MCP.
  Its first scan starts the live page, and the agent is told to give you the link.

- **The desktop app** (macOS, first version) shows the same page in its own window, keeps the
  scan fresh, and puts the total that is safe to remove in the menu bar. The MCP server and
  the CLI are inside it, and while it runs, agents get the link to its page. Its window
  also has a Remove button, for what you ticked or for one item: the app checks
  again, shows what goes and what it costs in a macOS dialog, and removes only if you say so there.

The plan and the safety rules are in [docs/design.md](docs/design.md).

## Using it

```bash
sparekit scan                    # ~/Developer, ~/Projects, ~/code, ~/src, if they exist
sparekit scan ~/work --json
sparekit explain 1a2b3c4
sparekit remove 1a2b3c4 5d6e7f8 --dry-run
sparekit restore                 # what can come back
sparekit rules                   # every rule it decides by, and what you changed
sparekit serve                   # the live page
```

The MCP server speaks stdio. For Claude Code:

```bash
cargo install --path crates/sparekit-mcp
claude mcp add --scope user sparekit -- ~/.cargo/bin/sparekit-mcp
```

### On Linux

The command-line program and the MCP server, as one file each that runs on any
distribution (x86_64 and arm64; nothing else to install). Into `~/.local/bin`, with no
sudo, checked against its sha256:

```bash
curl -fsSL https://raw.githubusercontent.com/yybd/sparekit/main/install.sh | sh
```

It ends by printing the command that connects Claude Code to the MCP server; the page
(`sparekit serve`) has the same for Codex, Cursor and Antigravity when they are installed.
On Debian and Ubuntu there is a package instead, on each version's
[release](https://github.com/yybd/sparekit/releases): `sudo apt install ./sparekit_*.deb`.
The same page has the two files as a `.tar.gz`, to put where you like.

It does there what it does on macOS, without the desktop app: `scan`, `remove`, `stop`
and `restore` from a terminal, `serve` for the page in a browser, and `run-policy` for a
machine nobody sits at. An agent's removal through MCP asks in a `zenity` dialog where
there is a screen. A machine with no trash keeps what was removed in a folder of
sparekit's own for 30 days (`hold_days`), then deletes it; `sparekit held` lists it, and
`sparekit held --empty` deletes it now. What was tried on Linux and what wasn't is in
[docs/linux.md](docs/linux.md).

With the desktop app, copy the command from its menu bar item instead: it points to the
server inside the app.

Every threshold sparekit decides by is yours to change, in `settings.json` in the state
folder: how many days keep a worktree or a build folder, what is always kept (`keep`),
which extra file names are copied out of build folders (`local_files`), and what to scan.
`sparekit rules` lists them with an example. Only you change them: no flag and no agent
tool lowers a rule, and every scan says what you changed.

A tool of your own that sparekit doesn't know (a private agent, a nightly script) can
say it is using a folder: it writes a small JSON file into `claims/` in the state folder,
and takes it away when it is done. A claim can only keep something, never free it.
How sparekit is built is in [docs/architecture.md](docs/architecture.md). How to add a
resource provider (something new to find) or a resource holder (a program that uses
resources), step by step, is in [docs/adding.md](docs/adding.md); the formats are in
[docs/providers.md](docs/providers.md).

State (the last scan, the removal log, the lock, and copies of git-ignored files from
removed worktrees under `saved/`) lives in
`~/Library/Application Support/sparekit/` (on Linux `~/.local/state/sparekit/`), or
wherever `SPAREKIT_STATE_DIR` points.

## Setup

```bash
brew bundle            # rustup
rustup default stable
cargo build --release   # target/release/sparekit and sparekit-mcp
cargo test              # every test builds its own throwaway repos in a temp dir
```

The desktop app is built separately, because it needs Tauri:

```bash
cargo install tauri-cli --version '^2' --locked
crates/sparekit-app/build-app.sh      # target/release/bundle/macos/sparekit.app
cargo test -p sparekit-app
```

It is signed for this machine only (ad hoc), not notarized. Move it to `/Applications`
before you connect an agent to the server inside it: the command holds the app's path.

## Reporting a problem

The page ends with "Report a problem" and "Suggest a change", and the app's menu bar item
has "Contact Support…". Each opens a message in your own mail program, to
support@bdtech.app, with sparekit's version and your macOS version. Nothing is sent for you.

## License

MIT
