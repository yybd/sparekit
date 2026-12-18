# Architecture

How sparekit is built, and where each rule lives. Every other document points here for the
shape; the safety rules themselves are in [design.md](design.md#safety-rules--every-module-keeps-them),
and the provider format in detail is in [providers.md](providers.md).

## Four parts

```
            interfaces:  the page · the CLI · the MCP server
                                  |
   core:  actions · methods · the floor · evidence sets · verdicts · removing · log
             |                    |                       |
         providers             holders                platform
   resources: what is there   who uses them        every question asked
   and what it takes          and how              of the system
```

| Part | What it is | Where |
|---|---|---|
| **Core** | Decides and removes. Holds the closed lists, the floor of questions, the evidence set and the verdict, the removal itself, the log | `provider.rs`, `evidence.rs`, `remove.rs`, `scan.rs`, `model.rs` |
| **Providers** | Find resources of the kinds they declare, and answer the questions about them | `provider::ALL`, one file each |
| **Holders** | Programs that use resources: how to tell them, and how to ask them what they use | `holders/`, one file each, `holders::ALL` |
| **Interfaces** | How sparekit is talked to: the page, the CLI, the MCP server and its clients | `web.rs` and `page.html`, the `sparekit` crate, `interfaces/mcp.rs` and the `sparekit-mcp` crate |

Beside them, **claims** (`claims.rs`) are a holder that declares itself in a file, with no
code, and the **platform** (`platform.rs`) is every question asked of macOS.

**The rule under all of it: what is outside the core can make sparekit know more. Only
the core decides, and only the core removes.** A provider answers and never permits. A
holder adds facts and never frees. A claim can only keep.

## The life of one resource

1. **A provider finds it** (`discover`), of a kind it declared, with the facts it found.
2. **The core admits it** (`provider::admit_one`): a kind not declared, or a removal
   method its kind's action doesn't allow, makes it shown only.
3. **Holders add what they know**: open conversations, running sessions, a registry of
   worktrees, claims. The rules that turn those into "keep" are the core's, the same for
   every holder.
4. **The core asks its own questions** (`evidence::ask_use` and the passes in `scan`):
   a program with a file open in it, the user's "always keep", a claim, what removing it
   frees.
5. **The core builds the evidence set** (`evidence::of_item`): every question of the
   kind, each with where its answer came from, whether that was read, and what it found.
6. **The core decides**: it may go only when every question was read and found nothing
   (`evidence::allows`). A test build stops when the verdict and the set disagree.
7. **A person approves** what they saw, on the page, in a terminal or through an agent.
8. **The core looks again** (`provider::find`, then `remove`): the same resource, the same
   fingerprint, the core's questions asked again, "always keep" and claims read again,
   and the approval matching what is there now.
9. **The core removes it** by one method of its closed list, logs it, and measures what
   was freed.

## What is declared, and where

| What | Declared in | Held by |
|---|---|---|
| The **action** of a kind: show, trash, vendor, stop, worktree | the provider's `kinds` | `admit_one`; a kind declared `show` hands out nothing removable |
| The **methods** an action may use | `Action::methods`, core | `admit_one` refuses any other |
| The **floor**: the questions every resource of an action answers | `Action::floor`, core | `every_kind_answers_the_floor_of_its_action` |
| The questions the **core** answers itself | `ENGINE_ASKS`, `ENGINE_ANSWERS`, core | `evidence::ask_use`, the passes in `scan` |
| The questions a **kind** adds | the provider's `kinds` (`asks`) | the floor test |
| The **facts** that answer each question | the provider's `answers` | a test build stops on a fact nobody declared |
| The **words** of a provider's facts and kinds | the provider's `words`, each kind's `name`; every language in `lang/*.json` | `every_fact_has_its_words_on_the_page` |
| What a provider **looked at** | `Source`s it adds while it looks | the page and the CLI show them all one way |
| How a **holder** is told and asked | its file in `holders/` | `a_list_that_is_not_there_is_absent_and_one_that_is_broken_is_unreadable` |

**Why the evidence set is judged in the core, though each resource declares it.** The
provider declares what must be asked of its resources and answers it. The core keeps the
floor, so no provider can ask less; asks the questions that are the same for every
resource once; and judges every set the same way. A provider that judged its own could, by
one mistake, say all is clear. This is the same split as removing: a provider never
removes, and never permits.

## The closed lists

Both are the core's. A provider chooses from them; adding to either is a change to the
core, with the owner's word.

- **Actions** (`Action`): `show`, `trash`, `vendor`, `stop`, `worktree`.
- **Methods** (`Method`): `trash`, `simctl-delete`, `simctl-runtime-delete`,
  `rustup-uninstall`, `terminate`, `simctl-shutdown`. A worktree is removed by the
  worktree transaction, the core's own (`remove.rs`), which is not yet a `Method`.

**The worktree transaction** is the removal of a worktree: copy out the ignored files git
doesn't keep, write the intent to the log, `git worktree remove`, check what happened and
log it. What decides that a worktree may go is its evidence set, like any resource's; the
transaction is only how it is removed, as moving to the Trash is.

## Adding

**A provider.** A file with a `Provider`: its kinds (each with a name, an action and the
questions it asks), the facts that answer each question and their English, `discover` and
`find`. A line in `provider::ALL`, and the words of its facts and kinds in `lang/*.json`.
A new kind starts as `show`; moving it to removing is one line in its declaration, with the
owner's word. The tests say what is missing.

**A holder.** A file in `holders/` with a `Holder`: its id and name, the programs and apps
it runs as, and whichever parts it has: where it makes worktrees, how its list of
conversations is read, a registry of the worktrees its sessions hold, its sessions running
now, those not archived, its scratch folder. A line in `holders::ALL`. No text in any
language names it. A tool that wants no code writes a claim instead.

**An interface client.** A function in `interfaces/mcp.rs` that says whether the client
is on this machine, whether sparekit is connected to it, and how to connect it, and a line
in `CLIENTS`.

## Words

One word for each thing, in code, documents and the page.

| Word | What it is | Not |
|---|---|---|
| **resource** | Something that takes disk or memory: a folder, a simulator, a process, a worktree | thing, entry |
| **kind** | A family of resources under the same rules: `build-dir`, `sim-device` | category, type |
| **provider** | Finds resources of the kinds it declares, and answers the questions about them | module, scanner |
| **action** | What may be done with a kind: show, trash, vendor, stop, worktree | method |
| **method** | The command that carries out an action: `trash`, `simctl-delete` | action |
| **holder** | A program that uses resources: Claude, Codex, Xcode, a private tool | agent (except where it is one), adapter |
| **claim** | A holder that declares itself in a file, with no code | lock |
| **interface** | How sparekit is talked to: the page, the CLI, the MCP server | link, connection |
| **question** | One check that has to be made before an action | condition, rule |
| **floor** | The questions the core requires of every resource of an action | |
| **evidence set** | Every question of one resource, where its answer came from, and what it found | |
| **fact** | One sentence as data: a code and its values | reason, message |
| **source** | What a provider looked at in a scan | scope |

## Not built yet

What stage 3 of the plan still has to do, so this page says what is, not what will be:

- **Processes and worktrees are not providers yet.** They are judged by `procs.rs` and
  `classify.rs`; their kinds are declared in `provider::BUILT_IN`. A worktree's questions
  and the facts answering them are in `evidence::question`, not yet in a declaration.
- **Three structures, not one**: `Item`, `Worktree` and `AgentSession`.
- **A contract test kit**: every provider run on fixtures of its own, every declared
  question answered, every declared fact said somewhere.
- **The words check**: a test that fails when a word this page retires comes back.
- Two names still say "agent" where the word is holder: the `agent-temp` kind and
  `AgentDir`; and the report's `Item` is a resource.
