# The interfaces

*English · [עברית](he/interface.md)*

How sparekit is talked to. There are three interfaces over one core, and this page
specifies each: what it shows, what it lets a person do, and how it asks. The words are
those of [model.md](model.md). It describes the interfaces as they are to be: where one
doesn't yet do what this page says is in [gaps.md](gaps.md#in-the-interfaces).

## Three interfaces, one core

| | 1. The desktop app | 2. The CLI, with its page | 3. The MCP server |
|---|---|---|---|
| Who uses it | a person, at the machine | a person at a terminal; a script; a machine no one sits at | a person, through an AI agent |
| What it is | `sparekit-app`: a window, and an item in the menu bar | `sparekit`: commands, and `sparekit serve`, a local web server | `sparekit-mcp`: tools over stdio, started by the agent |
| How it shows | the page, in its window | text in the terminal; `--json`; the page in a browser | the tool's result, as text the model reads, and a link to the page |
| How it asks before acting | its own native dialog | y/N on the terminal; from the page, a dialog of the system | elicitation in the client, or else a dialog of the system |
| What it may do | scan, remove, stop (a quiet session too), restore later | all of it; a session's stop is refused; `run-policy` only here | scan, explain, remove, stop, restore; a session's stop is refused |
| Scans by itself | every 5 minutes with the window open, every hour without | `serve`: every 5 minutes | no: when the agent asks; its page every 5 minutes |

**The page is one.** `page.html` is the app's window, what `sparekit serve` opens in a
browser, and what the MCP server's link leads to. There is no second UI: a change to the
page is a change to all three.

**Rules every interface keeps:**

1. **An interface decides nothing and acts on nothing.** It asks the core for a scan,
   shows it, asks a person, and asks the core to act. No interface reads a holding and
   concludes; it shows the core's answer.
2. **The same resource says the same thing in all three**: its answer, its holdings, what
   is lost and how it comes back. They are built from the report's codes and values, so
   the CLI words them in English and the page in ten languages from the same data.
3. **Only ids from the last scan.** No interface takes a path, a pid or a name to act on.
4. **A person answers, through something the asker can't press.** The page can't answer
   its dialog; an agent can't answer its elicitation or set an argument that confirms;
   the CLI refuses without a terminal ([design.md](design.md#safety-rules--every-module-keeps-them),
   rule 7).
5. **Asking for more caution is open to all; asking for less is a person's.** A flag or a
   tool's argument can raise a threshold or leave a part out, never lower one or turn a
   kind on.
6. **Nothing hidden.** Each interface can show, for any resource, every check asked and
   its answer, and for any scan what was looked at and what couldn't be.
7. **Secrets stay out.** No command line of a process, and no name a process gave itself,
   is shown, logged or returned by any of the three.

## What every interface says of a resource

The model's concepts, and how each is shown. "The page" is also the app.

| The model | The page | The CLI | The MCP result |
|---|---|---|---|
| **Answer `candidate`** | listed under "What can go", with a tick | listed with its id | listed, with its id for `remove` or `stop` |
| **Answer `protected`** (use, value) | under "What stays, and why", by its reason | "kept:" and the reason | kept, with the reason |
| **Answer `missing`** (unknown) | under what stays, as "couldn't check", with what couldn't be read | the same words, and the source | the same; the agent is told nothing was assumed |
| **Answer `review`** | under what stays, as "yours to decide", with the tool's own way where there is one | the same | the same |
| **A holding** | one line: its words, built from its code and values, and whose it is | the same line, in English | the same line, in English |
| **The holding that decides the line** | the one that moves last (a signed package over "used recently") | the same | the same |
| **Every check and its answer** | "What was checked", on the resource | `sparekit explain <id>` | the tool `explain` |
| **What is lost, what comes back, what can't** | three parts, before the tick and in the dialog; a loss of the user's own is marked | the cost summary, before y/N | in the result of `remove` with `dry_run`, and in the question |
| **What the action reaches** | in the dialog: the build folders that go with a worktree, every process a stop ends | listed before y/N | listed in the question |
| **Frees disk or memory** | disk on the "Disk" screen, memory on "Memory & processes"; never one total | two lists, two totals | two lists |
| **"Frees at least"** | beside the size, and the only number that is summed | the same | the same |
| **A kind that is off** | named on the Rules screen with its switch; its resources not listed | named at the end of `scan` and in `rules` | named in the scan's result |
| **A source** | "where the last scan looked and what it couldn't check", per kind | the list at the end of `scan` | in the scan's result |
| **A kind this system can't act on** | listed, not offered, with why | the same | the same |
| **A kind this system has no source for** | not mentioned | not mentioned | not mentioned |

## The page

`page.html`, one file, with no build step and no library. Every sentence is built in the
page from the scan's data, in the chosen language.

### The screens

A header, five screens, and a footer. The screen is in the address (`#mem`), so a link can
open one.

```
 sparekit · tagline                 status · Scan now · language
 [ Disk ] [ Memory & processes (n) ] [ History ] [ Rules ] [ AI agent & terminal ]
 ---------------------------------------------------------------------------------
 the open screen
 ---------------------------------------------------------------------------------
 Report a problem · Suggest a change
```

| Screen | Opens with | Holds, top to bottom |
|---|---|---|
| **Disk** (`#space`, the first) | what can be removed, at least; free space and the disk's size | the disk's bar (can go, in the Trash, used); the Trash's line, or sparekit's own trash and its days; **What can go**: a search box, groups by kind or by project, each resource with its tick, and the one button; **What stays, and why**: one line a reason; notes of the scan |
| **Memory & processes** (`#mem`) | what stopping would give back, at most; free memory and its total | the RAM's bar by its parts, the swap's meter, running VMs; **What can be stopped**: a search box, forgotten processes with ticks, the one button; **What runs**: agent sessions with their memory and what they started, then processes kept and why |
| **History** (`#hist`) | | every removal, stop and restore: when, what, what was checked then, the measured space, and whether it came back, with the way back |
| **Rules** (`#rules`) | | **Your rules**: every threshold with its value, its default and whether it was changed; "Advanced", off until ticked, to change them; where the file is. **How each kind is judged**: for each group, where the last scan looked and what it couldn't check, a row for each kind (when it is offered, how it goes, how it comes back, its switch), then what always stays. **Modules**, off until ticked: every kind, provider, check, holder and the platform, as declared and as the last scan found it ([below](#the-modules-view)) |
| **AI agent & terminal** (`#agent`) | | the sentence to give an agent; which agents are connected, and the command for one that isn't; the command for a terminal |

- **The header's status** says when the last scan was and when the next is, "scanning…"
  while one runs, and the last error when one failed. "Scan now" starts one.
- **The count on "Memory & processes"** is how many processes can be stopped.
- **A group is one line until opened**: its name, how many, how many are ticked, what
  removing costs and what it gives back.
- **The one button** names how many are ticked and what they give back, and sends exactly
  those ids.

### The states of a screen

| State | What the page shows |
|---|---|
| No scan yet | the header says a scan is running; the screens are empty with one line saying so; no totals |
| Scanning, with an earlier scan | the earlier scan, marked with its time; ticks stay; the button stays |
| The scan failed | the earlier scan if there is one, and the error in the header; nothing new is offered |
| Nothing can go | "What can go" says so in one line; "What stays, and why" is still full |
| A source couldn't be read | what it could name is under what stays as "couldn't check", and the source is named on the Rules screen and in the scan's notes |
| The settings can't be read | a line at the top of every screen, with the file and why; ticks and buttons are off, since nothing may be removed |
| The scan is of another machine or another version | not shown: a new scan is asked for |
| The page can't ask (over SSH, no dialog) | the ticks choose what goes into the commands; no button asks: the commands for a terminal and an agent are in its place |
| A request is with the person | the button is off and says the question is open in a dialog |
| A request ended | what went and what stayed, each with why, where it was asked, with the way back |
| A resource changed since the scan | at the dialog it is left out and named; after, it is under what stayed |
| The app isn't running (the MCP's own page) | the same page, served by the MCP server |

### The modules view

For whoever keeps sparekit working: every module, with what it declares and how it did in
the last scan. On the Rules screen, under "Modules", off until ticked. It is there to show
the failures that break toward keeping and so stay quiet: a holder whose records changed
format reads as unknown and keeps everything; a provider whose source moved finds nothing;
a check that always fails never lets anything be offered.

| Module | From its declaration | From the last scan |
|---|---|---|
| **Kind** | its action, the checks it chooses with their parameters, what is lost, what comes back and what can't, whether it frees disk or memory, its switch | how many were found, how many are offered, how many stay and by which holdings |
| **Provider** | its source and its kinds | the source read, absent or unreadable, and why; how long it took |
| **Check** | whether it applies to every resource or to the kinds that choose it; the holdings it can find | how many resources it answered for, how many it found a holding on, how many it couldn't look at, and why |
| **Holder** | the program, how its processes are told, which records it reads | each record's reading: read, absent, closed, broken, a version it doesn't know, elsewhere; how many states it read; how many processes under its sessions were own, asked and unknown |
| **Platform** | the system, and its step in the order a system opens in | which facts it gave and which it couldn't; which methods it can carry out here |

- **A module that didn't do its work is first in its list and marked**: a source not read,
  records unreadable, a check that couldn't look, a method the system can't carry out.
  When there is one, the Rules screen says so in one line above "Modules", ticked or not.
- **Everything here comes from the declarations in the code and from the report.** Nothing
  is written by hand in the page, so nothing here can fall behind the code.
- **It is read-only**, but for what a person can already change: a kind's switch and the
  thresholds. A check, a holder or a provider can't be turned off here: that is a change
  to the code, with the owner's word where it lets more go ([model.md](model.md#8-rules)).
- **No path of a secret and no command line**: a record's place is named as its holder
  declares it, and a process by its program's name.

### What the page asks of its server

| Request | Does | Needs |
|---|---|---|
| `GET /` , `/icon.png` | the page | `Host` is `127.0.0.1` or `localhost` |
| `GET /api/state` | everything the page shows: the report, the disk and memory now, the Trash, the rules as they are now, the history, whether it can ask, where its last request stands, which agents are connected, the system's name | the same |
| `GET /api/id` | which sparekit serves here, so the MCP server can find the app's page | the same |
| `POST /api/rescan` | starts a scan | the custom header |
| `GET /api/memory` | the ten programs that take most of each part of the RAM | the custom header |
| `POST /api/open-trash` | opens the Trash, or sparekit's own trash, in the file manager | the custom header |
| `POST /api/act` | `{ verb: remove | stop | restore, ids }`: a fresh dry run, then the system's dialog | the page's key |
| `POST /api/rules` | a change to a threshold: saved at once when it keeps more, after a dialog when it offers more | the page's key |

The page refreshes its state every 10 seconds and the scan every 5 minutes.

### The parts in detail

`page.html`, served by `sparekit serve`, by the MCP server's first scan, and by the app. It
shows the latest scan and rescans every 5 minutes.

- **Who may reach it.** It listens on 127.0.0.1 only, answers only `Host: 127.0.0.1` or
  `localhost` (no DNS rebinding), and a rescan needs a custom header that no other web page
  can send.
- **What can go** opens it: every candidate of every kind in one list, grouped by kind or by
  project, each with a tick. A group is one line until it is opened: its name, how many, how
  many of them are ticked, what removing costs and what it gives back. Ticked to begin with:
  only what goes to the Trash or downloads again and holds nothing of the user's. A
  worktree, a simulator, an emulator with its apps or an agent's scratch folder waits for the
  user's own tick. The one button names how many are ticked and what they give back, and
  sends exactly those ids; the question and its answer are still the system's dialog.
- **What stays, and why**: one line for each reason (`stays` on every resource), with how
  many, how large, and what would free them. When only recent use keeps something,
  `ready_in_days` says when it can go. The reason shown is the one that moves last: a build
  folder used yesterday that also holds a signed package is listed under the package, not
  under "used recently". A worktree's line counts its size without the build folders listed
  on their own.
- **By project**, a repo stands with its worktrees and its build output. A worktree's
  project is its repo. The project is always worked out, whichever grouping is open,
  because that is how shared work is protected.
- **Memory and processes, the history, the rules and the agent's commands** are screens of
  their own. What went and what stayed after a request shows where it was asked, with the
  way back.
- **How each kind is judged** (decided by the owner on 2026-12-17), on the Rules screen, for
  each type: where the last scan looked and what it couldn't check, then a row for each kind
  (when it is offered, how it goes, how it comes back, and its switch), then what always
  stays whatever the settings say. The numbers in the sentences are the settings as they are
  now. A test fails when a kind or a threshold has no words, and a debug build stops on a
  kind it doesn't know.
- **Languages.** The page builds every sentence from the scan's data, so a language is one
  dictionary. Ten today: English, Spanish, French, German, Portuguese, Russian, Chinese,
  Japanese, Arabic and Hebrew. The first time it opens in the browser's language. Each is one
  file, `src/lang/<code>.json`, with the words of the page, the menu and the dialogs, and a
  test fails when one lacks a text, a value or a list's line that English has. No native
  speaker has read the translations other than Hebrew yet. Arabic and Hebrew turn the page
  right-to-left, and paths and branch names stay left-to-right inside it.
- **Which agents are connected.** The page looks in the settings of Claude Code, Codex,
  Antigravity and Cursor for sparekit's MCP server, and offers the command only to one that
  lacks it. It reads those files and never writes them, and passes on nothing but a yes or a
  no.
- **Writing to us** (asked for by the owner on 2026-12-17). The page ends with two links,
  "Report a problem" and "Suggest a change", and the menu bar item has "Contact Support…".
  Each opens the user's own mail program on a message to `support@bdtech.app` with the
  subject `sparekit <version> — Support` (or `— Feedback`), the name first and in English in
  every language. sparekit sends nothing itself. The message starts with the version, the
  system's version and the surface, and nothing about the machine's files: no path, no
  resource, no log. The links are made by the core (`contact.rs`) and come to the page with
  its state; the app's window opens a link only when it is a mail to that address.

### Removing from the page

Asked for by the owner: in the app's window on 2026-12-16, in any browser on 2026-12-17
(the core's `ask.rs` and `web.rs`). The page only asks: `POST /api/act` with a verb
(`remove`, `stop`, `restore`) and ids. The process that serves the page runs a fresh dry run,
opens a dialog *of the system* with what is left of the ids, what each one holds and what it
costs, and only the user's answer there calls `remove`, which checks each resource once more.
The page can't answer the dialog. Resources go one at a time, so quitting the app waits for
the one being removed and starts no other.

- **Who may ask.** Each run of the server makes a random key and writes it into the page it
  serves; a request must carry it in a header. Another web site can't read the page (no
  CORS), can't send the header (a preflight this server never grants), and can't reach the
  server under another name (the `Host` check); a request that names a foreign `Origin` is
  refused. Another program of the same user could read the key, and gets what the page gets:
  a dialog.
- **Who answers.** The app shows its own dialog, a window of its own
  (`sparekit-app/src/dialog.rs`), native and out of the page's reach: what happens comes
  first (deleted right away, worktrees, the Trash), what all of a group share is said once,
  a loss of the user's own is red, Return does nothing and Escape cancels. `sparekit serve`
  and the MCP server's page show an alert through `osascript`, with the words passed as
  arguments, never as script: Cancel is the default button, and an alert nobody answers in
  ten minutes is a no. It holds the first ten resources in full and counts the rest, which
  the page lists. Each says every loss in the page's own words for it, in the page's
  language.
- **Nobody to ask.** Over SSH, or where no dialog of the system can be shown, the page gets
  no key and shows the commands for the terminal and the agent instead of buttons.

### Asking on Linux

Asked for by the owner on 2026-12-19: where an agent's client can't ask, and for the page
outside a terminal, Linux shows a dialog of `zenity`, whose button that removes is not the
default. Its rules, and the owner's choice on X11, are in
[linux.md](linux.md#asking-a-person).

### The disk and the memory

The disk and the memory on top of the page are live, read at every refresh (10 seconds), not
at the scan. It is information only: sparekit offers no button that "frees RAM". An amount
of memory is not a resource; a process is.

- **The bar of the RAM's parts**, split as Activity Monitor does: in use (wired, programs'
  own and compressed), and available (free, and cached files, which macOS gives up when
  asked). The pressure level is macOS's own. The wired part is the system's, its drivers and
  the graphics: stopping programs doesn't make it smaller.
- **The swap has a meter of its own**, under the RAM's, because it is on the disk: how much
  of the room set aside for it there is used. macOS grows that room as needed.
- **Each part opens the ten programs that take most of it** (`GET /api/memory`, with the
  page's header). A program is all its processes, an app's helpers counted as the app, by
  name only. It is read when a part is opened, not at every refresh: one `top` reads every
  user's processes.
- **What the system doesn't say per process is said, not guessed.** macOS gives no program's
  wired memory, and counts a program's compressed and swapped memory as one number, at its
  size before compression. What it takes of the RAM is estimated at the compressor's own
  ratio and marked ≈, its size before compression on hover. macOS writes many programs'
  compressed memory to the swap together, so the swap has no list. Linux gives swap and
  nothing of zswap. A program's RAM is its resident size, shared pages counted in each, as
  its footprint leaves out some of what is compressed.
- **Virtual machines running now** are named (`apple` for Apple's Virtualization, as Docker,
  OrbStack and UTM run; `parallels`; `qemu`, the Android emulator and others). Their memory
  is their process's own, not wired: macOS compresses an Apple VM's like any program's.
  sparekit shows them and doesn't stop them.

## The dialog

The one place a person says yes. It has four forms, and each says the same things in the
same order:

| Form | Where | Default |
|---|---|---|
| The app's own window (`sparekit-app/src/dialog.rs`) | the desktop app | Return does nothing; Escape cancels |
| An alert of the system (`osascript`; `zenity` on Linux) | the page from `sparekit serve` or the MCP server; an agent whose client can't ask | Cancel; unanswered in ten minutes is a no |
| y/N on the terminal | `sparekit remove`, `stop`, `held --empty` | N; refused with no terminal |
| Elicitation | an MCP client that supports it | the client's own |

**What it says, in this order:**

1. **What happens**: deleted right away, removed as a worktree, moved to the Trash, held by
   sparekit and deleted in so many days, or asked to end.
2. **What all of the group share**, once.
3. **Each resource**, by name: what it loses, how it comes back, and what can't come back.
   A loss of the user's own is marked (red in the app's window).
4. **Everything the action reaches**: the build folders that go with a worktree, the
   ignored files that will be copied out, and for a stop every process it ends, each by
   its program's name and its role.
5. **What was left out since the tick**, and why.

The first ten resources are in full and the rest are counted; the page lists them all.
The words are the page's own for each loss, in the page's language. A yes covers exactly
what was shown: anything that changed after it is refused and asked again
([model.md](model.md#7-core)).

## The desktop app

**Status: approved by the owner on 2026-12-15; a first macOS version is built**
(`crates/sparekit-app`, built with `build-app.sh`). It can remove since 2026-12-16; it is
not released.

**The shell is Tauri 2.** The crate links `sparekit-core` and opens the page in the system's
own web view (WKWebView on macOS, WebView2 on Windows). No JavaScript build, no second UI.

| Option | For | Against |
|---|---|---|
| **Tauri 2** (chosen) | Rust, like the core; window, menu bar item, bundle, signing and a Windows installer in one tool; the same shell later on Windows | a large dependency tree in `Cargo.lock` |
| `wry` + `tao` directly | fewer crates | bundling, menu bar and installer by hand |
| Swift app around the CLI | smallest on macOS | a second language, and nothing of it carries to Windows |
| Electron | familiar | ships a browser to show one page |

The app crate stays out of the workspace's `default-members`, so `cargo build` and
`cargo test` for the CLI and the MCP server stay fast.

**The window.** The app calls the core's `web::start`, as `sparekit serve` does, and opens
the window on that `http://127.0.0.1:<port>/`. The page, its API and its protections
(loopback only, the `Host` check, the rescan header, the key) are the same ones. The page
gets no access to the app's native side: Tauri gives a page loaded from a URL no commands
unless they are granted, and none are. The window doesn't leave its own address; any other
link opens in the browser.

**Scans on a timer**: every 5 minutes while the window is open; every hour when only the
menu bar item is there; right away from "Scan now", and when the window opens on a scan
older than 5 minutes.

**The menu bar item.** Its title is the total that is safe to remove ("189 GB"). Its menu:
how many resources that is and when they were measured, Open sparekit, Scan now, Copy the
Claude Code command, Contact Support…, Quit. Nothing in it removes anything. It reads
`last-scan.json`, so a scan by the CLI or an agent updates it too. It speaks the system's
language, when it is one of the page's. Closing the window leaves the app in the menu bar,
without a Dock icon; Quit ends it.

**The MCP server.** Agents start an MCP server themselves, as a process they talk to over
stdio, so the app can't *be* that process. It ships it: `sparekit-mcp` and the `sparekit`
CLI sit inside the bundle, next to the app's own binary, at the same version as the core.

- The page's "connect" line shows the bundled server's real path, with a copy button:
  `claude mcp add --scope user sparekit -- /Applications/sparekit.app/Contents/MacOS/sparekit-mcp`.
  The app doesn't edit any agent's settings itself.
- **One page and one timer.** With the app running, the MCP server gives the app's link and
  starts nothing. The app writes its address to `page.json` in the state folder; the server
  checks that a sparekit page with the same state folder really answers there before using
  it, and otherwise starts its own page, on its own port, with its own 5-minute scans. It
  checks on every call, so quitting the app doesn't leave a dead link.
- Removal through the MCP asks as it always does (elicitation, or the system's dialog), and
  works with the app closed.

**What the first version leaves out:**

- Restoring from the window (the CLI and the MCP server do it), starting at login, automatic
  updates.
- A public release. The first build is for this machine, signed ad hoc. A release needs a
  Developer ID signature and notarization, which is a separate step. It can't go in the Mac
  App Store: the sandbox forbids `lsof`, `simctl` and reading other apps' folders.
- The menu bar item opens on a click, but not through the accessibility press action (seen
  with System Events), so VoiceOver may not open it. The same commands should also be in the
  app's own menu.
- macOS may ask once whether sparekit may read other apps' data (Docker's, OrbStack's and
  UTM's folders): it asks per app, and an app isn't covered by what the terminal was allowed.
- An app opened from Finder doesn't see the shell's variables, so a custom `ANDROID_HOME`
  isn't known to it; the default SDK folder is.

Windows is not part of this; what it needs is in [windows.md](windows.md).

## The CLI

`sparekit`, one binary. Text for a person, `--json` for a program. It prints in English.

| Command | Does | Flags |
|---|---|---|
| `scan [folders…]` | scans, saves the scan, prints what can go and what stays, then the sources, the rules and the kinds that are off | `--json`; `--recent-days N` (can raise, not lower); `--no-size`; `--no-devices`, `--no-caches`, `--no-ai`, `--no-processes` |
| `explain <id>` | one resource: what it is, every check and its answer, what removing costs | |
| `remove <id>…` | looks again, shows the cost, asks y/N, removes one at a time | `--dry-run` (shows and gives the token, removes nothing); `--json` |
| `stop <id>…` | the same for forgotten processes; an agent session is refused | `--dry-run`; `--json` |
| `restore [id…]` | with no id, lists what can come back; with ids, puts them back | `--json` |
| `receipt` | every removal: what was checked then, the measured space, whether it came back | `--json` |
| `rules` | every threshold, its default and what was changed; the kinds that are off | |
| `modules` | every kind, provider, check, holder and the platform, as declared and as the last scan found it; those that didn't do their work first | `--json` |
| `held` | on a machine with no trash: what sparekit holds and when each is deleted | `--empty` (asks, from a terminal only); `--json` |
| `run-policy` | removal by a policy installed beforehand ([policy.md](policy.md)) | `--dry-run`; `--json` |
| `serve` | the page on `127.0.0.1`, with a scan every few minutes | `--port`; `--every MINUTES`; `--no-open` |

- **`--yes` is refused**: a script or an agent with a shell could pass it as easily as a
  person.
- **Exit codes**: 0 when it did what was asked; 1 when something was refused, kept or
  failed; 2 when the command itself was wrong (no folder to scan).
- **With no terminal**, `remove` and `stop` say where a person can answer: the app, the
  page, or `--dry-run`.
- **`--json`** gives the report ([below](#the-report)) for `scan`, and for the others the
  same facts as the text, as data.

## The MCP server

`sparekit-mcp`, over stdio. The agent's client starts it; the app ships it and shows the
command that connects it, and edits no agent's settings itself.

| Tool | Does | Arguments | Marked |
|---|---|---|---|
| `scan` | scans, and returns what can go and what stays, with the link to the page | `roots`; `recent_days` (can raise only); `devices`, `caches`, `ai`, `processes` (leave a part out) | read-only |
| `explain` | one id from the last scan | `id` | read-only |
| `remove` | removes ids from the last scan, after the person says yes | `ids`; `dry_run` | destructive |
| `stop` | stops forgotten processes by id; an agent session is refused | `ids`; `dry_run` | destructive |
| `restore` | with no ids, lists what can come back; with ids, puts them back | `ids` | not destructive |

- **A scan's result names every module that didn't do its work**, in one line each ("Codex's
  records couldn't be read: nothing they could name is offered"), so an agent can say why
  less is offered than the user expects. It has no tool that changes a module.
- **Every scan returns the link to the page**, and the agent is told to give it to the
  user: what the model says is a summary, the page is the whole of it.
- **It asks through elicitation** when the client supports it, and otherwise through a
  dialog of the system. No argument confirms.
- **What it has no tool for**: the settings, a policy, `held --empty`, stopping a session.
  An agent can read what was done.
- **One page.** With the app running, the server gives the app's link and starts nothing.
  Otherwise it starts its own page on its own port.
- **The result is text for a model**: short, in English, ids beside names, no path of a
  secret and no command line.

## The report

What a scan saves (`last-scan.json`), what `scan --json` prints and what `/api/state`
carries as `report`. Every interface shows this and nothing else. Its `version` goes up
whenever a reader of an older one would get a newer one wrong; another version, or
another machine's, isn't read.

| Field | What it is |
|---|---|
| `version`, `machine`, `scanned_at`, `scanned_at_iso` | which report, of which computer, when |
| `roots` | the folders scanned |
| `worktrees`, `items`, `processes` | the resources: worktrees, other resources on the disk, forgotten processes |
| `sessions` | agent sessions that run, with their memory |
| `totals` | sizes, and "frees at least" summed |
| `scope`, `sources` | what was looked at and what couldn't be, as data and in words |
| `notes`, `other_notes` | what the scan has to say besides |
| `rules`, `keep`, `skipped`, `local_files`, `recent_days`, `save_limit_bytes` | the settings this scan decided by |
| `kinds_off` | the kinds the user turned off: found and checked, not listed |
| `settings_file`, `settings_error` | where they are read from, and why they couldn't be |
| `prunable`, `local_snapshots` | worktree records with no folder; Time Machine's snapshots |
| `modules` | how each provider, check and holder did in this scan: read or not and why, and its counts. What a module declares is not in the report: it is in the code, and the page gets it with its state |

Every resource carries: `id`, `kind`, `name`, `key`, `path`, `project`, `in_worktree`;
`size_bytes`, `sized_at`, `frees_bytes`, `mem_bytes`, `swap_bytes`, `cpu_secs`,
`last_used`; what its action frees (`frees`: `disk` or `memory`), how it goes (`method`),
what it reaches besides itself (`reach`) and the other files it takes (`extra_paths`); its
answer (`outcome`, `removable`), the line that says why it stays (`stays`) and when it may
go (`ready_in_days`); every check asked and its answer (`evidence`); its holdings
(`holdings`), each with its code, its values and its `type` (`use`, `value`, `unknown`,
`review`); what it loses (`loses`), how it comes back (`comes_back`) and what can't
(`gone`); what else is worth knowing (`facts`); who works in it (`users`); what must be
unchanged when it goes (`fingerprint`); and what couldn't be read (`errors`). A worktree
and a session add their own parts.

## The look

The owner's rules for every screen and dialog (the last five approved on 2026-12-20):

- **Type, space and hairlines carry the structure.** No framed cards, no pills, no accent
  stripes.
- **Numbers are what the eye finds first**: sizes in one column, the same unit in a list.
- **Colour means something or isn't there**: red only for a loss of the user's own.
- **One button on a screen acts**, and says what it will do and how much.
- **Right-to-left is whole**: Arabic and Hebrew turn the page; paths, ids and branch names
  stay left-to-right inside it.
- **Nothing moves by itself** but the numbers that are live.
