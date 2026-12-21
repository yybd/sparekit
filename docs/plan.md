# The plan: building the model

*English · [עברית](he/plan.md)*

How the code is brought to [model.md](model.md), in stages. Each stage has a goal, what it
builds, its steps, and the tests that end it. A stage is done only when its tests pass and
its lines have left [gaps.md](gaps.md); when the last stage is done, gaps.md and this page
have nothing left to say and go.

**Status:** stages 0 to 8 are built (21.12.2026). Stage 9: steps 9.1 to 9.3 are built (9.2 and 9.3 wait for their hand checks); the steps after them wait.

## What specifies what

One home for each fact. The plan adds no definition of its own:

| What | Where |
|---|---|
| The seven concepts, the five rules, the cases | [model.md](model.md) |
| Every format, field by field: kind, provider, check, holder, claim, `skip_kinds`, platform | [providers.md](providers.md) |
| How each module is added, taken out, kept, tested and documented | [adding.md](adding.md) |
| The safety rules, each kind's and each holder's behaviour, the ways in | [design.md](design.md) |
| Where each thing lives in the code | [architecture.md](architecture.md) |
| What a policy may do | [policy.md](policy.md) |
| Each system | [systems.md](systems.md), [linux.md](linux.md), [windows.md](windows.md) |
| Where the code differs today | [gaps.md](gaps.md) |
| The three interfaces: screens, states, the dialog, the commands, the tools, the report | [interface.md](interface.md) |
| The core's inner interfaces, which no page above gives | [below](#the-cores-inner-interfaces) |

## Rules of the build

They hold in every stage.

1. **Safety first, form after.** Stages 1 and 2 close the holes; stages 3 to 5 change the
   code's form and may not change what is offered; stages 6 to 9 add.
2. **No stage offers more without the owner's word.** Every stage ends with the fixture
   comparison (stage 0): the candidates before and after. A resource offered after and
   not before is named in the commit, and needs the owner's word
   ([model.md](model.md#8-rules), rule 4). A resource kept after and offered before is
   named too, with the holding that keeps it.
3. **A test first.** Each change starts with a test that fails for the reason the change
   exists, and ends with it passing.
4. **Tests work only in temp dirs they made.** On this machine sparekit is tried with
   `scan` and `--dry-run` only, never `remove`.
5. **The suite stays green between commits.** One logical change is one commit; a stage
   is several.
6. **Words in ten languages** for every new holding, kind and source, in the same commit.
7. **A change to a safety rule of [design.md](design.md#safety-rules--every-module-keeps-them)
   is not in this plan.** If a stage seems to need one, it stops and asks.
8. **The docs move with the code:** the stage's lines leave gaps.md, a "not yet so in the
   code" note leaves the page it is on, and a module written in the model's form takes its
   documentation into its code ([adding.md](adding.md#documenting-a-module)).

## The end of every stage

The same list closes each one, after the stage's own tests:

- [ ] `cargo test --workspace` passes on macOS, and CI passes on Linux x86_64 and arm64.
- [ ] `cargo clippy --workspace` gives no new warning.
- [ ] The fixture comparison: nothing offered that wasn't, unless named and approved.
- [ ] `sparekit scan` on a real Mac and a real Linux machine, read by hand against the scan
      before the stage: every difference is one the stage meant.
- [ ] `sparekit remove --dry-run` of one resource of each action, on the same machines.
- [ ] The page opens, lists and explains, in English and in Hebrew.
- [ ] The stage's lines are gone from gaps.md, and the docs say what the code does.

## The core's inner interfaces

What the stages build inside the core, where no other page gives a format. Illustrations,
as in the model; the names may change when written.

```rust
/// What one look at the machine gave, shared by every check in a scan. Each part is
/// either read or not: a part not read is "couldn't look" for every check that needs it.
struct Facts {
    open_files: Result<OpenFiles, Why>,   // OpenFiles also names processes read in part
    processes:  Result<Vec<Process>, Why>,
    states:     Vec<(HolderId, Read<Vec<State>>)>,   // what each holder read
    claims:     Read<Vec<Claim>>,
    settings:   &Settings,                // keep, skip_kinds, the thresholds
}

/// What an action on a resource would reach: itself, what is inside it, what a stop ends.
struct Reach {
    resources: Vec<ResourceId>,           // nested resources, kinds that are off included
    processes: Vec<Proc>,                 // pid, start time, role (Own / Asked / Unknown)
    known: bool,                          // false: a source inside couldn't be read
}

/// What a person, or a policy, said yes to. Matched again right before acting.
struct Approval {
    resource: ResourceId,
    fingerprint: String,
    method: Method,
    reach: Reach,                         // all of it: another identity needs a new yes
    by: By,                               // Person, or Policy { hash }
}

/// The platform's answer for one method on this system.
enum Can { Yes, No { why: &'static str } }      // platform::can(Method)

/// The core's one order (model.md, section 7).
fn scan(look) -> Report {
    // 1. every provider finds, kinds that are off included
    // 2. reach of each resource's action
    // 3. every check that applies is asked: Looked
    // 4. decide: candidate only when all looked and none found
    // 5. leave out of the list: kinds that are off, rows inside a row that goes
}
```

## The stages

| # | Stage | Kind of change | Needs the owner's word |
|---|---|---|---|
| 0 | The ground: the cases as tests, the fixture comparison | tests only | no |
| 1 | What wasn't looked at holds | keeps more | no |
| 2 | Identity, reach and approval | keeps more; stops ask for more | no |
| 3 | Checks as one thing | form only | no |
| 4 | Kinds: one format, the switch, the core's order | form, and a new setting | no: turning a kind on is a person's yes, at run time |
| 5 | Holders: one format, no holdings of their own | form only | for any holder rule that would offer more |
| 6 | The platform, per method | form; `review` in place of `missing` | no |
| 7 | The interfaces follow the model | the report, the page, the CLI, the MCP result | no |
| 8 | Documentation in the code | comments and one test | no |
| 9 | Windows | a new system | at each step of its opening |

Stages 0 to 2 are in order. Stages 3, 4 and 5 are in order too: kinds list checks, and
holders feed a check. Stage 6 needs 3. Stage 7 needs 2 to 6. Stage 8 needs 3 to 7. Stage 9
needs 6 and 7.

---

### Stage 0 — The ground

**Goal:** every later stage can show what it changed and that it broke nothing.

**Builds:**

- **The cases as tests** (`tests/cases.rs`): one test for each of the fifteen cases of
  [model.md](model.md#13-cases-the-model-must-hold), by its name. A case the code doesn't
  hold yet is written now and marked `#[ignore = "stage N"]`, with the stage that will hold
  it. Nothing is left as prose.
- **The fixture comparison:** the made-up machine of `tests/providers.rs` grows until it
  has a resource of every kind, kept and offered, and a session with processes under it. A
  test writes the answer of every resource on the disk (kind, name, place, answer,
  holdings) and compares it with a file in the repo (`tests/fixture/answers-<layout>.json`,
  one a layout). Ids aren't in it: they are made from paths in a temp dir. Processes aren't
  either: what a process is told by depends on the computer's whole process table. A stage that changes an answer
  changes the file in the same commit, so the diff of that file is the stage's effect.
- **A second layout of the made-up machine**, as Linux lays it out (S6 of
  [systems.md](systems.md#the-shared-steps)), from the platform's places.

**Steps:** 1. grow the fixture; 2. write the comparison and its first file; 3. write the
fifteen cases; 4. the Linux layout.

**Ends when:**

- [x] fifteen tests are in `tests/cases.rs`; those that pass today pass (5, 6, 9, 15), the
      rest are ignored with their stage;
- [x] `the_fixture_answers_what_it_answered` passes, and
      `the_fixture_comparison_fails_when_an_answer_is_changed`;
- [x] every kind of `provider::ALL` has a resource in the fixture
      (`every_kind_has_a_resource_on_the_made_up_machine`): every kind on the Mac layout on
      macOS; on Linux, the programs left behind are started on macOS only;
- [x] `the_linux_layout_answers_the_same`;
- [x] the end-of-stage list, as far as a stage that changes no answer needs it: the suite
      on macOS, the new tests on Linux arm64 in a container; CI not yet run.

---

### Stage 1 — What wasn't looked at holds

**Goal:** rule 3. No missing answer, partial answer or unknown size ever lets something go.
Every change here keeps more.

**Closes in gaps.md:** a check not answered counts as looked at; a partial read of open
files on Linux; the policy's cap and unknown size; `agent-temp` among a policy's kinds; a
policy run ignoring `skip`; Claude Code's records read from one folder; two value holdings
giving `review`; a stop's one log line.

**Steps:**

1. **A check starts as not looked at** (`evidence.rs`): `of_item` starts every question as
   not asked, only an answer makes it `read`, and `Check::clear` no longer takes `off` as
   clear. A provider that doesn't answer a question it declared leaves the resource
   `missing`.
2. **A partial look at open files is no look** (`platform/procfs.rs`, `evidence.rs`):
   `open_files` returns, beside the list, the processes it read in part (a working folder
   read, the `fd` folder or `maps` not). The check "a file open in it" answers "couldn't
   look" for every resource with a place on the disk while there is one, and the scan
   names the process. *Built as:* the read fails, naming the process; one of another
   user's, or one that is ending, is not read in part. *Measured* on GitHub's Linux runners
   (21.12.2026): `systemd --user` and its `(sd-pam)`, on every systemd desktop, can't be read
   whole, and kept everything. The owner's word: the system's own programs read in part
   leave the folders alone ([linux.md](linux.md)); a setuid program of the user's still
   keeps every folder. CI runs the Linux tests in a process namespace of their own, so the
   runner's job service isn't the tests' machine.
3. **macOS the same** (`platform/macos.rs`): an `lsof` that ends early, or reports a
   process it couldn't read, is a partial answer too.
4. **Policy** (`policy.rs`): a resource of unknown size is left, not counted as nothing;
   `agent-temp` leaves `KINDS`; a run scans what `skip` allows and no more.
5. **Claude Code's records** (`holders/claude.rs`, `config.rs`): read from
   `CLAUDE_CONFIG_DIR` when it is set; not found while a `claude` process runs is
   `Unreadable { how: "elsewhere" }`.
6. **Value is `protected`** (`outcome.rs`): `release_files` and `build_local_files`.
7. **A stop writes the log before** (`procs.rs`): the intent line, synced, then the stop,
   then the result; a stop whose first line can't be written isn't made.

**Tests that end it:**

- [x] `a_check_that_was_not_answered_is_unknown`: a provider's question left unanswered
      gives `missing`, not `candidate`;
- [x] `a_check_turned_off_is_unknown`;
- [x] `a_process_read_in_part_keeps_every_folder` on a made-up `/proc` whose `fd` can't be
      listed, and `…_and_offers_again_when_it_reads`;
- [x] `a_policy_leaves_a_resource_of_unknown_size`, `a_policy_refuses_agent_temp`,
      `a_policy_scans_only_what_skip_allows`;
- [x] `claude_records_not_found_while_it_runs_are_unread`,
      `claude_records_follow_the_config_dir`;
- [x] `a_finished_package_is_protected`;
- [x] `a_stop_cut_off_leaves_its_first_line`;
- [x] the cases "something needed can't be read", "working folder read but open files
      not" and "a removal cut off part way" are un-ignored and pass;
- [x] the fixture's diff shows only resources that moved toward keeping;
- [ ] the end-of-stage list.

*Where stage 1 stands:* every named test above passes, the three cases are un-ignored,
and the fixture's answers didn't move. The suite passes on macOS; on Linux arm64 in a
container, as an ordinary user, it passes one test at a time (run in parallel, worktree
tests that were already flaky there still are; one memory test wants more processes than
a container has). Clippy gives no warning. A scan of a real Mac with the binaries before
and after: 9 of 522 resources moved, all from review to protected, and nothing new is
offered; a dry run of one resource of each of its three actions works. Not done: CI, a
real Linux machine, the page in both languages, and a test of an `lsof` that exits 1.

---

### Stage 2 — Identity, reach and approval

**Goal:** rule 5. An action goes only when it is known what it reaches, all of it passed
its checks, and the approval covers all of it.

**Closes in gaps.md:** an item's fingerprint is its last use; a stop's approval names the
session only; the three-minute rule; the case of two sessions sharing a server; a booted
simulator kept by a question no source answers.

**Steps:**

1. **The fingerprint tells the thing itself** (`items.rs`, each provider): a folder's
   fingerprint holds its device and inode from `platform::meta`, beside what it holds
   today. A folder made again at the same path no longer matches. `REPORT_VERSION` goes
   up: an older scan isn't read.
2. **`Reach`** (new, in the core): for each resource, what its action reaches. For a
   folder: the resources found under it. For a session: every process the stop would end.
   `known: false` when a source inside couldn't be read, which is an `unknown` holding.
3. **`Own`, `Asked`, `Unknown`** (`procs.rs`, `holders/claude.rs`): `WITH_IT` and the
   three-minute rule go. A process under a session is `Own` only when its holder tells it
   positively (an MCP server by name, its own `git`); `Asked` holds the session (use);
   any other is `Unknown`, an `unknown` holding.
4. **A shared process** (`procs.rs`): a process that another session's tree also uses is
   never ended by a stop; when that can't be told, no stop is offered.
5. **The approval covers the reach** (`procs.rs` `token_of`, `remove.rs`, `ask.rs`): the
   token is made of the resource, its fingerprint, its method and every process of the
   reach by pid, start time and role. Right before acting the reach is gathered again and
   compared: a process added, gone or replaced refuses and asks again; a process that
   became busy keeps the session. The dialog lists what will end.
6. **A booted simulator: who holds it now** (`procs.rs`; decided by the owner on
   20.12.2026). `made_by` leaves the simulator kind: no source tells who booted one (its
   `launchd_sim` is launchd's child, and neither `simctl` nor the system log says). What
   the question stood for, whether anyone still needs it, is asked by `use` and `recent`,
   for each device apart:
   - **`use`** holds it when a process names its UDID on its command line (`simctl spawn`,
     `simctl io`, `xcodebuild -destination id=…`), named by its program when that is
     known; when a process addresses simulators with no UDID (`booted`, an `xcodebuild`
     with no `id=`), which holds every booted one; when Simulator.app shows that device's
     window, and when window titles can't be read, Simulator.app open holds every one, as
     today; when Xcode's `debugserver` is attached to a process under it; when Xcode builds
     or tests for it; and when the processor time of its `launchd_sim` tree moved from the
     scan to the recheck more than an idle device's would (`worked`), as for the other
     stop kinds.
   - **`recent`**: its last use is the latest change under its data folder
     (`Devices/<UDID>/data`), not its boot time. How long it has run is said as that, and
     never as its last use.
   - A sign that couldn't be read is an `unknown` holding on every device it could hold.
     Right before the stop all of it is gathered again, for the same instance (the pid and
     start time of its `launchd_sim`).
   - The page says what was looked for and not found, never that no one needs it.

**Tests that end it:**

- [x] `a_folder_made_again_at_the_same_path_is_another_resource` (the first case);
- [x] `a_replaced_process_needs_a_new_approval`, with the same number of processes (the
      second case);
- [x] `a_process_started_with_the_session_is_not_its_own_by_that`: a child at +60 seconds
      that the holder can't tell keeps the session;
- [x] `an_mcp_server_by_name_is_its_own`, `a_shell_command_is_asked`;
- [x] `a_server_two_sessions_share_is_never_ended` and
      `…_no_stop_is_offered_when_it_cant_be_told` (the third case);
- [x] `a_folder_and_one_inside_it_are_counted_once_and_acted_on_once` (the sixth case);
- [x] `the_dialog_names_every_process_the_stop_ends`;
- [x] on a made-up `simctl` and process list: `a_simulator_a_process_names_is_kept`,
      `…_a_process_without_a_udid_keeps_every_booted_one`,
      `a_simulator_with_its_window_open_is_kept`,
      `…_window_titles_unread_keep_every_one`,
      `a_simulator_xcode_debugs_is_kept`,
      `a_simulator_used_lately_is_kept_whatever_its_boot` (booted a week ago, its data
      changed five minutes ago), `a_simulator_that_worked_since_the_scan_is_not_stopped`,
      `a_simulator_replaced_since_the_scan_is_not_stopped`, and
      `a_simulator_no_sign_holds_is_offered`, with each sign in turn shown to keep it;
- [ ] on a real Mac, by hand: a quiet session of the Claude app is listed with the
      processes its stop would end; `--dry-run` only;
- [x] the fixture's diff shows sessions that moved toward keeping, and no resource offered
      that wasn't, except booted simulators no sign holds (the owner's word, 20.12.2026);
- [ ] the end-of-stage list.

*Where stage 2 stands:* every named test above passes, and cases 1, 2, 3 and 14 are
un-ignored. *Built as:* a fingerprint takes the folder's volume, its number there and when
it was made (the last change to the folder itself where the system keeps no such date),
since a number may be given again right after a delete. A wrapping shell (`sh -c …`) is
the role of what it wraps, a copy of a process not yet replaced by what it starts is that
process, and what a process tells passes to everything under it. `Reach` has no `known`:
a source that couldn't be read is a holding of its own, as everywhere else. A share is
told from TCP connections only. A folder's reach is gathered at the scan; at the removal
the folder is found again through its provider. Which device a Simulator.app window shows
isn't read, so an open Simulator.app holds every one. The suite passes on macOS, and on
Linux arm64 in a container as an ordinary user, one test at a time (one memory test wants
more processes than a container has). Clippy gives no warning. A scan of a real Mac before
and after: of 525 resources none moved, and nothing new is offered; the running simulator
is held by the Claude app's `simctl spawn`. No quiet session existed on that Mac, so the
hand check saw sessions listed with the processes their stop would end, none of them
offered. A dry run of one resource of each action works. Not done: CI, a real Linux
machine, the page in both languages.

---

### Stage 3 — Checks as one thing

**Goal:** a check is one declaration with one implementation
([providers.md](providers.md#a-check)). No answer changes.

**Closes in gaps.md:** checks are not one thing yet.

**Builds:** `CheckDecl` (`id`, `applies`, `finds`, `look`), `Looked` (`NotApplicable`,
`CouldntLook`, `Found`), the list `checks::ALL`, and `Facts`.

**Steps:**

1. **The types and the list**, with the core asking `checks::ALL` beside the old way, and
   a debug build that stops when the two disagree on any resource.
2. **The checks on every resource move first**, one a commit, out of `ENGINE_ASKS` and
   `evidence.rs`: a file open in it; "always keep"; programs' records and claims; whether
   it can be done here; whether it frees enough.
3. **The shared chosen checks are written once**: recent use (today in `caches.rs`,
   `tools.rs`, `versions.rs`, `ai.rs`, `agent_temp.rs`, `items.rs`), a process inside.
   Each provider's copy goes when its kinds choose the shared one.
4. **The checks only one kind needs** stay with their provider, as `CheckDecl`s the core
   asks like any other: uncommitted changes, a finished package, a file no build makes,
   locked, the newest of its platform, a project that names the version.
5. **The old way goes**: `ENGINE_ASKS`, `ENGINE_ANSWERS`, a provider's `answers`. The
   evidence a resource carries is built from the declarations.
6. **Names** (`model.rs`, the report): "blockers" and "facts" become holdings;
   `model::Check` becomes the check's answer. `REPORT_VERSION` goes up.

**Tests that end it:**

- [x] for each check, beside it: it finds its holding, finds none where there is none,
      and a failure is `CouldntLook`;
- [x] `every_check_declares_what_it_finds`: a holding a `look` returns and `finds` doesn't
      list stops a test build;
- [x] `every_holding_has_its_words_in_ten_languages`;
- [x] `a_check_on_every_resource_cant_be_refused`: no kind's declaration can leave one out;
- [x] `not_applicable_comes_only_from_the_checks_own_rule`;
- [x] **the fixture's diff is empty**: this stage changes no answer;
- [x] the scan of a real Mac, before and after, differs only in names;
- [ ] the end-of-stage list.

*Where stage 3 stands:* every named test above passes. *Built as:* `checks::ALL` holds 30
declarations: six on every resource (a file open in it, what is kept inside it, "always
keep", claims, whether it can be done here, whether it frees enough), why a kind is only
shown, and 23 a kind chooses by name, the worktree's eight among them. Each declares the
question it is shown under, so the page's questions stay as they were. A kind names its
checks, and a holding's type comes from its declaration, which is what the scan answers
(`outcome`). The core looks at its checks through their declarations; a check a kind
chooses is looked at by its provider while it finds the resource, since it needs what the
provider read, and recorded there (`Look::Recorded`). A worktree's are looked at by its
evidence set. Recent use is one implementation beside its declaration, but kinds whose
recent use had codes of their own keep them, so no answer changes. No debug build ran the
old way beside the new: the old one is gone in the same change, and the fixture's answers
and a real Mac's scan stood in for it. The report says `holdings` for `blockers`, and the
evidence set's entries are `model::Answer`; `REPORT_VERSION` is 7. On the way: a process
started between the two runs of `ps` had no name, and so no role (its own commit). The
fixture's answers didn't move. A scan of a real Mac before and after: of 529 resources,
none differs in its answer, its holdings or whether it is offered. The suite passes on
macOS and on Linux in a container as an ordinary user; clippy gives no warning. Not done:
CI, a real Linux machine, the page in both languages.

---

### Stage 4 — Kinds: one format, the switch, the core's order

**Goal:** a kind is a line in its provider with its action, its checks and its words
([providers.md](providers.md#a-kind)); the user turns it on and off; hiding never drops a
holding.

**Closes in gaps.md:** there is no switch per kind; there is no list of retired ids;
`worktree-builds` is a provider of its own; the cases of a kind that is off.

**Steps:**

1. **`Kind { id, name, action, checks, loses, comes_back }`** in place of `to_trash(…)`,
   `show(…)`, `vendor(…)` and the lists of question ids; each provider moves in its own
   commit. `loses` and `comes_back` say what can't come back
   ([adding.md](adding.md#documenting-a-module)).
2. **The core's order** (`scan.rs`): find everything, reach, ask, decide, and only then
   leave rows out. The build folders of a worktree that goes whole are dropped at the last
   step, not before the checks.
3. **`skip_kinds`** (`settings.rs`): read and checked; an id no kind has is an error that
   stops every removal; an id in `RETIRED` is valid. `RETIRED` starts empty.
4. **The sixth check on every resource**: a kind the user turned off. It finds a holding
   of type use on a resource of that kind and on any resource whose reach holds one; a
   reach not known is `unknown`.
5. **Acting refuses** a resource of a kind turned off since the scan (`remove.rs`,
   `procs.rs`), and a policy never acts on one (`policy.rs`).
6. **Turning on and off**: off is saved at once; on is saved only after a yes in a dialog
   of the system; both are a line in the log first (`rules-changed`).
7. **The report and the page**: the kinds that are off are named; each kind's row on the
   Rules screen has its switch. Words in ten languages.
8. **`worktree-builds` joins the worktrees provider**: one source, git. Its kind keeps its
   id.

**Tests that end it:**

- [x] `every_kind_chooses_checks_there_are`, `every_kind_has_its_words`;
- [x] `a_kind_that_is_off_is_not_listed_offered_or_acted_on`;
- [x] `a_worktree_holding_a_build_folder_of_a_kind_that_is_off_is_kept_and_says_why`, and
      `an_unrelated_worktree_is_judged_as_before` (two cases);
- [x] `a_kind_turned_off_after_the_scan_refuses_the_removal`;
- [x] `an_id_no_kind_has_stops_every_removal`, `a_retired_id_is_valid`;
- [x] `turning_a_kind_on_needs_a_yes`, `…_off_is_saved_at_once`, both logged first;
- [x] `a_policy_never_acts_on_a_kind_that_is_off`;
- [x] `rows_are_left_out_only_after_deciding`: a build folder left out of the list still
      gave its holding;
- [x] the fixture's diff is empty with no kind off, and shows only the off kind's effect
      with one off;
- [x] on the page, by hand: a switch turned off hides the kind and names it; turning it on
      opens the system's dialog;
- [ ] the end-of-stage list.

*Where stage 4 stands:* every named test above passes, and the two cases of a kind that is
off are un-ignored. *Built as:* every kind is a `Kind` literal in its provider; `loses` and
`comes_back` name words that were already there, and a contract test holds that each has
them. The kinds went over in one commit, not one per provider, and `worktree-builds` in a
second. The check "a kind the user turned off" (`off`) is declared with the other checks on
every resource and asked as the evidence is settled, so a scan and the check again before
acting ask it alike; a worktree, which has its own evidence set, gets it from the scan.
What would remove a resource of a kind that is off is kept by `inside` (`reach_off`), even
when something else keeps it too, so the reason is said; a reach not known stays
`reach_unknown`. The build folders of a worktree that would go whole are looked for only
while their kind is off: with every kind on, no answer changes. Rows of kinds that are off
are left out last, after reach and the verdicts; the report gives `kinds_off`, an added
field, so `REPORT_VERSION` stays 7. Acting refuses one by the settings as they are now; a
policy filters them before it chooses. Turning on and off goes through the rules request
(`"kinds"`): off is saved at once, on asks the system's dialog with a row for each kind;
the log line `rules-changed` carries `kinds` and is written before the file. The CLI names
them at the end of `scan` and in `rules`. A fixture test turns off each kind in turn: only
its rows go, and what changes elsewhere is a `reach_off`. The fixture's answers didn't
move. A scan of a real Mac before and after: of 533 resources, none differs (a first run
differed only in files open at that moment, and a second, the other way round, in none). On
the page, by hand, in Hebrew, with a state folder of its own: a switch turned off was saved
and logged, named on the Rules screen, and its kind left the list at the next scan; turning
it on opened the system's dialog with the kind's row, and nothing changed while it waited.
The dialog was closed unanswered. The suite passes on macOS and on Linux in a container as
an ordinary user, but for the known `memory` test that needs 20 processes; clippy gives no
warning. Not done: CI, a real Linux machine, the page in English.

---

### Stage 5 — Holders: one format, no holdings of their own

**Goal:** a holder says what is and never what may go
([providers.md](providers.md#a-holder)). One check reads every holder's states.

**Closes in gaps.md:** holders find holdings themselves; agents with no records have no
holder; the names that clash.

**Steps:**

1. **`Holder { id, name, programs, packages, apps, is, makes, records, child }`**,
   `Records`, `Read` (`Absent`, `Unreadable`, `Read`) and `State`, with each holder in its
   own file and its own commit: Claude Code, the Claude app, Codex, Antigravity, Cursor.
2. **A session's holdings leave the processes provider** (`procs.rs`): the holder reads a
   session into a state; the check on programs' records says what it holds. The worktrees
   provider no longer tells a Claude Code worktree by its path (`discover.rs`): `makes`
   does.
3. **The worktree kind stops asking Claude's records as questions of its own**: the check
   on every resource already does, for every program.
4. **Programs with no records get holders** (`holders/others.rs`): Gemini CLI, Aider,
   opencode, Amp, Copilot CLI.
5. **Taking a holder out is tested**: a test removes each holder in turn from the list and
   compares the fixture; what becomes offered is written in the test, so the cost of
   removing one is known beforehand.
6. **Names**: the report's `holders` field (every process in a folder) becomes `users`;
   `memory::Holder` becomes a program's share; `held` becomes `own_trash`.
   `REPORT_VERSION` goes up.

**Tests that end it:**

- [x] for every holder with records: read, broken, absent, elsewhere, and a version it
      doesn't know;
- [x] `no_holder_finds_a_holding`: nothing in `holders/` names a holding's code (a test
      reads the folder);
- [x] `one_check_reads_every_holders_states`;
- [x] `a_new_holder_adds_no_words`;
- [x] `taking_a_holder_out_offers_exactly_these`, for each;
- [x] `a_holders_records_that_changed_format_are_unknown_and_the_rest_stays_offered` (the
      fifth case);
- [x] **the fixture's diff is empty**;
- [x] the scan of a real Mac with Claude Code, the Claude app, Codex and Cursor open, read
      by hand against the scan before;
- [ ] the end-of-stage list.

*Where stage 5 stands:* every named test above passes. *Built as:* a holder is one
`Holder` literal in its own file, with `makes` (the worktrees, scratch folders and data it
makes) and `records` (where each list is and how it is read into `Read`); a session, a
lease, a conversation and an app's open session are `State`s, and `Unreadable` carries
what was read before it broke. The five holders went over in one commit, not one each.
The core reads every holder's records (`hosts.rs`) and says what was looked at, and one
check, `records.rs`, says what the states hold: on a worktree, on a session and on an
agent's temp folder. It isn't asked of every resource: with records unread, a build folder
would be kept for a fact about worktrees. A session's children are told by its own
holder's rules, which is stricter for a holder that isn't Claude Code (before, it got
Claude's). The words of those checks take the holder's name (`{agent}`); the codes keep
their names (`unread_desktop`, `tree_held_desktop`, `tree_proc_claude`), and the Claude
app's launcher is still told in `classify.rs`. Codex and Antigravity have no version or
"elsewhere" to read. Taking a holder out: a test leaves out each in turn
(`holders::every`) on the made-up machine with a lease of the Claude app and an open Codex
conversation; out, the app offers its leased worktree, Codex its conversation's, and the
rest offer nothing. Names: the report's `holders` is `users`, memory's `Holder` is
`ProgramShare` (served as `programs`), the module `held` is `own_trash`, with
`own_trash_dir` and `own_trash_days`; the folder on disk, the log's events and the `held`
command keep theirs. `REPORT_VERSION` is 8. The fixture's answers didn't move. A scan of a
real Mac with Claude Code, the Claude app, Codex and Cursor open, before and after: of 534
resources, one session differed, and it differed the other way when the two ran in the
other order: a session working at that moment. On the page, by hand, in English and in
Hebrew: each holder's records asked by name, every one read. The suite passes on macOS and
on Linux in a container as an ordinary user, but for the known `memory` test; clippy gives
no warning. Not done: CI, a real Linux machine.

---

### Stage 6 — The platform, per method

**Goal:** the platform gives facts and says for each method whether it can carry it out;
the same cases pass on every system ([model.md](model.md#7-core)).

**Closes in gaps.md:** the platform doesn't answer per method; "can't be done here" is
`missing`; the case of a method the system can't carry out.

**Steps:**

1. **`platform::can(Method) -> Can`** on every system, in place of asking `can_change`,
   `ONLY_KINDS` and the trash folder apart. `can_change` and `ONLY_KINDS` stay as the
   system's gates and feed it.
2. **The check "can it be done here"** reads `can`: a method the system can't carry out
   is a `review` holding (`not_here`, `no_trash` leave `missing`).
3. **Bringing back is a method too**: `restore` asks `can` before it starts.
4. **Words by system** (S5): the page says "Trash", "Recycle Bin" or sparekit's own trash,
   and doesn't name kinds the system has no source for.
5. **The shared cases run on every system**: `tests/cases.rs` runs on the macOS layout and
   on the Linux layout of the made-up machine, and in CI on both systems.

**Tests that end it:**

- [x] `every_method_has_an_answer_on_every_system` (the compiler, and a test over
      `Method`'s variants);
- [x] `a_method_the_system_cant_carry_out_is_review_and_shown`;
- [x] `a_kind_with_no_source_here_is_not_shown`, `a_kind_not_opened_here_is_shown_under_review`;
- [x] `restore_refuses_a_taken_path`, and `…_where_the_system_cant_bring_back`;
- [ ] fourteen of the fifteen cases pass on both layouts and both systems in CI; the one
      still ignored is the goal's ([after the plan](#after-the-plan));
- [ ] `checks/linux`: the hand checks on a real Linux desktop and a server with no trash;
- [ ] the end-of-stage list.

*Where stage 6 stands:* every named test above passes but the hand checks on a real Linux
machine; the cases pass on both layouts on macOS and on Linux in a container, and wait for
CI at the next push. *Built as:* each system's file answers `can(Method)` and `can_back(Method)` with a
`match` that names every method; macOS carries out all of them, Linux all but `simctl`'s.
`Config::can(kind, method)` joins it with `can_change`, `ONLY_KINDS` and, for the Trash,
whether there is one or a folder of sparekit's own; the check `here` reads it, so
`not_here` and `no_trash` are review holdings, found by the check and no longer by the
provider (`caches::trash` keeps only "another disk"). A worktree's goes through
`Config::can` too. Bringing back asks `Config::can_back` before anything else, in
`restore` and in the list of what can come back; what no system brings back (a tool's
delete, a stop) keeps the words of the tool. The kinds a machine has no source for (no
Xcode, no iPhone backups, no `simctl`) are `Config::no_source`, read from the places: the
state gives them as `system.no_source`, and the Rules screen leaves them out. "Recycle Bin"
waits for a system that has one. The cases run on the macOS layout and then the Linux one
in the same test (`both`), on every system, so CI runs them on both systems with no change
to the workflow. On Linux the four simulator tests are left to macOS, and a test of its own
holds that a simulator `simctl` lists anyway is review and never acted on. Unit tests whose
resources go to the Trash give the made-up machine a folder to hold them (`holding_in`).
The fixture's answers didn't move. A scan of a real Mac before and after: of 535
resources, none differs (a first run differed in two sessions, each the other way round:
working at that moment). On the page, by hand: with the seven kinds of a machine with no
Xcode named, the Rules screen went from 30 rows to 23, and back. The suite passes on macOS
and on Linux in a container as an ordinary user, but for the known `memory` test; clippy
gives no warning. Not done: `checks/linux` on a real desktop and on a server with no trash,
and CI, which runs at the next push.

---

### Stage 7 — The interfaces follow the model

**Goal:** the app, the CLI with its page and the MCP server each show what
[interface.md](interface.md) says, and the same resource says the same thing in all three.
Earlier stages already changed the interface where their change needed it (the dialog in
stage 2, the switch in stage 4, the words by system in stage 6); this stage closes the
rest and holds the whole with tests.

**Closes in gaps.md:** everything under "In the interfaces" but the app's restore, login
and updates.

**Steps:**

1. **The report** (`model.rs`): each holding carries its type; each resource says what its
   action reaches and whether it frees disk or memory; the kinds that are off are listed.
   The report's fields get a test that names every one. `REPORT_VERSION` goes up.
2. **The four answers look different**: `missing` as "couldn't check" with what couldn't
   be read, `review` as "yours to decide" with the tool's own way, on the page, in the
   CLI and in the MCP result.
3. **Lost, comes back, can't come back**: three parts, on the resource and in every form
   of the dialog.
4. **The dialog, in its four forms**, says the five things in the one order, the reach
   included.
5. **The states of a screen**: each row of the table in interface.md is checked against
   the page, fixed where it differs, and held by a test that gives the page a state and
   reads what it shows.
6. **The CLI and the MCP result**: `scan` and `rules` name the kinds that are off;
   `explain` lists every check with its answer by the new names.
7. **The modules view** ([interface.md](interface.md#the-modules-view)): the report's
   `modules` (how each provider, check and holder did in the scan); the declarations given
   to the page with its state; "Modules" on the Rules screen; `sparekit modules`; the line
   in the MCP's scan result for a module that didn't do its work.
8. **The look**: the page is read against the rule (no framed cards, pills or accent
   stripes), and what breaks it is changed.

**Tests that end it:**

- [x] `the_three_interfaces_say_the_same`: for every resource of the fixture, the page's
      state, the CLI's `--json` and the MCP tool's result give the same answer, holdings,
      loss and reach;
- [x] `every_field_of_the_report_is_named`: a field added without a line in interface.md
      fails;
- [x] `every_state_of_a_screen_shows_what_it_says`, one case a row;
- [x] `the_dialog_says_the_same_in_every_form`, and `…_names_everything_the_action_reaches`;
- [x] `no_interface_takes_a_path`, `no_tool_confirms`, `no_tool_writes_the_settings`
      (they hold today; they are named here so they stay);
- [x] `no_interface_shows_a_command_line`;
- [x] `every_module_is_in_the_modules_view`: every kind, provider, check and holder of the
      code's lists is there, with nothing written by hand;
- [x] `a_holder_whose_records_are_broken_is_first_and_marked`, and the same for a source
      not read and a check that couldn't look, in the page, in `sparekit modules` and in
      the MCP's scan result;
- [x] `the_modules_view_changes_nothing_but_a_switch_and_a_threshold`;
- [x] by hand, in the app, in a browser and through an agent: one removal, one stop and
      one restore of fixture resources in a temp dir, in English and in Hebrew;
- [ ] by hand: the page with a screen reader, and at a narrow width;
- [ ] the end-of-stage list.

*Where stage 7 stands:* every named test passes, on macOS and on Linux in a container,
and so do the hand checks of a removal, a stop and a restore; a screen reader is not done.
*Built as:* one question, built by `ask::prepare`, is what all four forms of the dialog
show: the CLI's y/N and the MCP's question (and its `dry_run`) print `Question::text`, the
app's window and the system's alert draw the same groups; each resource says what it
loses, how it comes back and what can't (`gone`, declared by its kind), then what the
action reaches (a worktree's build folders, every process a stop ends), and last what was
left out since the tick. The old per-interface summaries are gone. `said.rs` gives each
resource's line from the report alone, and the CLI's scan and the MCP's result print it:
the four answers by name, the deciding holding first, the three parts and the reach;
`explain` lists every check with its answer. The report (version 10) gives each holding
its `type`, each resource `frees` and `gone`, and carries `modules`: each provider's
state, time and unread sources, each check's counts, each holder's records and the
processes under its sessions, and which methods the system can carry out.
`modules::declared` reads what each module declares from the code, for the page and
`sparekit modules`. The page decides its state in one pure function, `screenState`, and
the modules view in another, `modulesModel`; the tests run both in node, taken from the
page as it is (skipped, and said, where there is no node). `/api/state` serves only a scan
of this computer. The MCP's tools moved to `tools.json`, which the tests read. Fixed on
the way: settings that can't be read now turn the page's ticks and button off; the colour
rule broke in five places (now weight or a line); an empty simulator said it lost its
apps' data; the page and the dialog marked different losses as the user's own (a test
now holds their lists equal). One row of interface.md changed to what the page does: a
page that can't ask keeps its ticks, which choose what goes into the commands. The
fixture's answers didn't move. A scan of a real Mac against stage 6: 538 resources, none
differs on the second run (the first differed in one folder in use at that moment).
`remove --dry-run` and `stop --dry-run` of one resource per method gave the scan's answer.
The page, by hand, in English and in Hebrew, at a phone's width: the three parts, the
modules view (one check that couldn't look: an NDK no project pins), and a table that
first didn't fit and now wraps. The suite passes on macOS and on Linux in a container as
an ordinary user, but for the known `memory` test; clippy gives no warning (the toolchain
moved to 1.100 on the way and asked for three sorts by key). By hand, on throwaway worktrees and a stand-in dev server in a temp
folder with a state folder of its own: removal and restore on the page in English and in
Hebrew, removal in the terminal's y/N, removal (Cancel first) and restore through an agent
over the MCP server, removal, restore and the stop in the app; each asked the same
question, and the log names each by where it came from. A removal the app refused as
"changed since the scan" (the agent had removed and restored the worktree after the app's
scan) said why but not what to do; it now says to scan again, with the button. Not done:
a screen reader;
`checks/linux` on a real machine; CI, which runs at the next push.

---

### Stage 8 — Documentation in the code

**Goal:** every module documents itself in the one form, and a test holds it
([adding.md](adding.md#documenting-a-module)).

**Closes in gaps.md:** no test holds the documentation form.

**Steps:**

1. **The comments**: every provider, check, holder and platform file, and every kind's
   line, under its headings, ending with `Tested by` and the tests' names.
2. **The test** (`contract.rs`): reads the source; a module without a heading fails, and
   so does a `Tested by` that names a test that doesn't exist.
3. **design.md shrinks**: each provider's and holder's section keeps one line and what
   belongs to no single module; the rest is now in the code.
4. **gaps.md keeps only what Windows and the goal still lack**; this page keeps stage 9.
   Both go when those are done.

**Tests that end it:**

- [x] `every_module_is_documented_in_its_form`;
- [x] `every_test_a_module_names_exists`;
- [x] removing a heading from one module, by hand, fails the first; renaming a test fails
      the second;
- [x] the link check over `docs/` and `docs/he/` is clean;
- [ ] the end-of-stage list.

*Where stage 8 stands:* every named test passes; step 4 is not done as written. *Built as:*
the 79 modules (6 providers, 31 checks, 10 holders, 2 platforms, 30 kinds) have their
comments in the form, each ending with the tests that hold it; kinds sit one to a line.
`contract.rs` finds every module from the code's own lists, so a module added without its
comment fails, and so does a `Tested by` naming a test its file lacks (`fn` right after
`#[test]`); only a sort's own headings count, so prose around them is free.
`every_link_in_the_docs_resolves` is the link check, as a test: every relative link and
anchor in `docs/` and `docs/he/`, anchors made as GitHub makes them. By hand: a heading
taken out of Codex's holder failed the first test, a test renamed in `tests/evidence.rs`
the second, each naming the module's file and line. design.md went from 821 lines to 589:
each provider and holder keeps one line naming its file; what belongs to none stays (the
quiet session of the Claude app, finished packages, files no build makes, the recheck, the
holders' table, who works in a folder). The facts design.md had that no comment said (the
Cursor version its fields come from, the evidence for the Claude app's leases) went into
the comments first. Found on the way, and fixed apart: a simulator whose apps folder
couldn't be read was taken for an empty one and offered for `simctl delete`, which can't
be undone; it is now couldn't check (`device_unread`). Also found, and put in gaps.md: a
check's declared holdings and who finds them differ in several checks, and a list of paths
no test runs. Step 4 asked gaps.md to keep only what Windows and the goal lack; the code's
and the interfaces' other gaps are real and still open, so they stay. The fixture's
answers didn't move; a scan of a real Mac against stage 7, 541 resources, none differs (a
first run differed in one simulator that shut down between the two scans). A dry run of
one resource per method gave the scan's answer. The suite passes on macOS and on Linux in a
container as an ordinary user, but for the known `memory` test; clippy gives no warning.
Not done: CI, which runs at the next push.

---

### Stage 9 — Windows

**Goal:** sparekit on Windows, opened in the order every system opens in
([systems.md](systems.md#opening-a-system-step-by-step), [windows.md](windows.md)). Each
step ends on a real machine and needs the owner's word to open the next.

| Step | What | Ends when |
|---|---|---|
| 9.1 | `platform/windows.rs` answers every fact; paths to one form (`one_form`, `inside`) | the suite compiles and passes on GitHub's Windows runner; the path tests pass |
| 9.2 | Who works inside a folder | its tests pass, each way of finding failing alone included; a real scan is read by hand against the system's own tools; only `scan` ships |
| 9.3 | The Recycle Bin: moving to it and bringing back | `can(Trash)` is yes; a build folder goes and comes back on a real machine; the fifteen cases pass on the Windows layout |
| 9.4 | Kinds that come back by themselves | each kind opened in `ONLY_KINDS` with the owner's word, after its hand check |
| 9.5 | Android, WSL disks, then worktrees | the same, worktrees last |
| 9.6 | Stopping a process | only once there is a way to ask one to end; until then `can(Terminate)` is no, and the case passes as a refusal |
| 9.7 | The app and its installer | a signed installer; the dialog checked by hand |

**Tests that end it:** the end-of-stage list on Windows too, and CI on three systems.

*Where stage 9 stands:* 9.1 is built. *Built as:* `platform/windows.rs` answers every fact
through `windows-sys`; `platform/winpath.rs` gives a path's one form and `inside`, by folder
and whatever the case, its tests running on every system. `open_files` says it couldn't
look until 9.2, so nothing is offered, and `can_change` closes the system.
`this_system_answers_every_fact` asks the real system, on every system. CI has a Windows
job; test files and tests whose scenes need Unix modes, links or `sh`, or a method Windows
doesn't carry out yet, are Unix only, each naming the step that brings it back. CI passes
on Windows (21.12.2026): 117 library tests run there, the integration files wait for their
steps. 9.2 is built: who works inside a folder is read from each process's memory, the
system's list of handles and its modules ([windows.md](windows.md#who-works-inside-a-folder)),
by rules in `platform/winopen.rs` whose tests, each way failing alone among them, run on
every system; `this_system_answers_every_fact` reads the real one on Windows's runner.
9.3 is built: the Recycle Bin, by a rename with the note Explorer reads
([windows.md](windows.md#the-recycle-bin)); the fifteen cases pass on Windows on the Linux
and the Windows layouts, those that need a later step or a Unix scene saying which (CI,
21.12.2026: 125 library tests, the cases and the providers' tests). A program's name is now
read the same from either system's path. *Not yet:* the hand checks, a scan on a real
Windows machine read against the system's own tools (Resource Monitor, `handle.exe`) and a
build folder gone to the bin and back there; `tests/safety.rs`, `tests/interfaces.rs` and
`tests/holders_out.rs` on Windows. Until the hand checks `can_change` stays closed.

## After the plan

Not stages of this plan; each is an open question of [design.md](design.md#open-questions)
and needs a decision first:

- starting from what the machine needs, and offering nothing more once it is reached (the
  case "the first action reached what the person needed" stays ignored until then);
- what frees space now apart from what frees it later;
- a stop's result after the machine settles;
- the scan's own cost, measured on a fixed set of projects.
