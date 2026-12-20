# Removal by a policy approved beforehand

*English · [עברית](he/policy.md)*

**A policy is a person's approval, given beforehand, for a machine no one sits at:** a
build server, a CI runner, a Mac mini in a cupboard. It stands in for the approval a person
would give at removal, and for nothing else ([model.md](model.md#7-core): an approval is a
person's yes, or a policy installed beforehand). It decides nothing and removes nothing.

It is the one exception to safety rule 7 in [design.md](design.md), approved by the owner
on 2026-12-18: only for the kinds below, and only where a policy file is installed.
Without one, a person approves every removal. The code is `policy.rs`; the command is
`sparekit run-policy`. The words are those of [model.md](model.md).

## The rule

**A policy only narrows what a person would be offered. It never widens it.**

Everything the [core](model.md#7-core) does for a person's removal, it does for a
policy's: it asks every check, takes what a check couldn't look at as an unknown holding,
lets a resource go only when no check found a holding, looks again right before, carries
out one method of the closed list, writes the log and measures what was freed. The policy
only answers the one question a person would: "yes, remove this".

So a resource goes by a policy only when all of these hold:

- it is a `candidate`: no check found a holding of any type on it, neither a check that
  applies to every resource nor one its kind chose;
- its kind is one the policy names, from the list below;
- its kind is on: not in `skip_kinds`, and not in a part of the scan that `skip` leaves
  out. **Not yet so in the code:** a policy run scans `caches` and `ai` whatever `skip`
  says, and there is no `skip_kinds` yet;
- it has a place on the disk under one of the policy's folders;
- it is old enough, by its last use as the scan found it. A resource whose last use isn't
  known is not old.

The worst a policy written by the wrong hand can do is remove, without asking, what a
person would have been offered anyway, and only of kinds that come back by themselves.

## What a policy may allow

Only kinds from the core's closed list of kinds a policy may name
([model.md](model.md#7-core)): kinds whose action loses nothing that doesn't come back by
itself.

| Kind | Comes back by |
|---|---|
| `build-dir`, `worktree-build` | the next build |
| `cache` | the tool downloads it again (today `cache` only shows, so a policy never removes one) |
| `xcode-derived` | the next Xcode build |

Agents' scratch folders (`agent-temp`) are not on it: one may hold the user's own draft,
which nothing makes again (decided by the owner on 2026-12-20). A person may still remove
one when asked. **Not yet so in the code:** `policy::KINDS` still lists it.

Each is removed by its kind's own action and method, as for a person. A policy can't choose
another.

**Never by a policy, whatever the file says:** worktrees, models, devices and runtimes, tool
versions, processes and sessions. Each of those holds work that exists nowhere else, or
costs a download, or ends something running. They stay for a person. The list is in the
code; a file can't add to it, and adding to it needs the owner's word.

**A kind turned off is never acted on.** A policy that names a kind in `skip_kinds`, or in a
part of the scan `skip` leaves out, removes nothing of it. Turning a kind on again takes a
person's yes, as [model.md](model.md#2-kind) says; a policy is not that yes.

## The file

`policy.json` in sparekit's state folder:

```json
{
  "v": 1,
  "kinds": ["build-dir", "cache"],
  "roots": ["/Users/ci/work"],
  "older_than_days": 14,
  "max_per_run_gb": 50,
  "until": "2027-06-30"
}
```

- `v`: 1. No other version is read.
- `kinds`: at least one, each from the table above.
- `roots`: at least one, each a whole path. Removal only under these. There is no default.
- `older_than_days`: how long since last use. The scan's own rules for recent use count
  too, and the longer of the two wins: a policy can't make anything younger go.
- `max_per_run_gb`: more than 0. Each resource counts what the scan says removing it frees,
  or else its size. A removal that would take the run past it is left, and the run goes on
  to the next. **Not yet so in the code:** a resource with neither counts as nothing
  against the cap; by the model it is left.
- `until`: a date, `YYYY-MM-DD`, at most a year ahead. After its last day the policy does
  nothing until a person installs a new one.

A key sparekit doesn't know, or any value above that is wrong, makes the file not count. A
file that doesn't count removes nothing, and the run says why.

## Who approved it

An agent with the user's shell can write any file the user can. So the file counts only
when its owner shows that a person approved it:

- **Owned by root, and writable by no one else**: group and others can't write it (mode
  `0644`). Writing it takes `sudo`, which takes the administrator's password: that is the
  approval. sparekit, run as the user, reads it and can't change it; neither can an agent
  running as the user.
- **A plain file with one name.** A link, or a second name for the same file, doesn't count.
- A file with any other owner or mode is named in the run's output and does nothing.
- **A hash of its bytes names it.** Every log line a policy run writes carries
  `via: policy:<hash>`, so each removal says which policy allowed it.

## Installing one

Write the policy, then put it in place as root. On macOS:

```bash
sudo install -o root -g wheel -m 644 policy.json "$HOME/Library/Application Support/sparekit/policy.json"
```

On Linux the state folder is `$XDG_STATE_HOME/sparekit`, or `~/.local/state/sparekit`, and
the group is `root`.

`sparekit run-policy --dry-run` says whether it counts and what it would remove. To change
it, install it again. To stop it, `sudo rm` it.

## How it runs

`sparekit run-policy`, a command of the CLI only:

1. Read the policy. If it doesn't count, say why and stop. On a machine where sparekit only
   looks, stop too.
2. On a machine with no trash, delete what has waited `hold_days` in sparekit's own trash,
   as any removal there does. This comes before the scan, and happens even when nothing new
   goes.
3. Scan the policy's folders, as a scan for a person does, with the rules for recent use
   raised to the policy's age where it is longer.
4. Keep what is a `candidate`, of the policy's kinds, under its folders and old enough. Sort
   oldest first.
5. For each, in turn, until the cap: the core removes it, as for a person. It looks again
   through the provider (the same key, the same fingerprint, every check asked again),
   takes the policy as the person's approval, carries out the method, and writes the log
   line before and after. A resource that has a holding now is kept, and the reason is
   given.

`--dry-run` does 1, 3 and 4 and says what would go. It removes nothing.

sparekit adds no timer of its own. Run it from whatever the machine already uses to run
things on time: launchd, cron, the CI's own schedule.

**No other way in.** The MCP server has no tool that runs it, the page has no button for
it, and nothing a scan or a flag says can start it. An agent can read what it did.

## What stays the same

Every safety rule but 7 holds as it is: ids from this scan only, the look again right
before, the owner's own tool, what has a holding is kept, one removal at a time, the log
line before the removal, and what a check couldn't look at holds.

## What is reported

The run's output, and with `--json` the same as data:

- what went, or would go, and its size;
- what was kept at the look again, and why;
- how many were left because the cap was reached;
- the free space gained, measured.

Each removal is in the log like any other, with the policy's hash, so `sparekit receipt`
and the page's history show it. There is no notification: on a machine no one sits at,
whoever runs the command reads its output.
