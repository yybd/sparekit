# Removal by a policy approved beforehand

**Built.** The owner decided on 2026-12-18 that it is to be built, and approved this design
the same day: the four kinds below, the approval by a file owned by root, and a receipt in
the log as the only report. It loosens safety rule 7 ("the user confirms, not the agent")
for these kinds only, and only where a policy file is installed: without one, a person
approves every removal. The code is `policy.rs`; the command is `sparekit run-policy`.

## What it is for

A machine no one sits at: a build server, a CI runner, a Mac mini in a cupboard. It fills
with build output, caches and agents' scratch folders, and no one is there to answer a
dialog. Today sparekit can scan it and say what could go, and nothing more.

## The rule

**A policy can only narrow what a person would be offered. It never widens it.** A
resource goes by a policy only when the scan alone would offer it to a person (every core
question read and found nothing, every question of its kind answered), *and* the policy
allows its kind, its place and its age, *and* it comes back by itself.

So the worst a policy written by the wrong hand can do is remove, without asking, what a
person would have been offered anyway, and only of the kinds that come back.

## What a policy may allow

Only kinds whose removal loses nothing that doesn't come back by itself:

| Kind | Comes back by |
|---|---|
| `build-dir`, `worktree-build` | the next build |
| `cache` | the tool downloads it again |
| `xcode-derived` | the next Xcode build |
| `agent-temp` | goes to the Trash; `restore` brings it back until it is emptied |

Never by a policy, whatever the file says: worktrees, models, devices and runtimes, tool
versions, processes and sessions. Each of those either holds work that exists nowhere
else, or costs a download, or ends something running. They stay for a person.

## The policy file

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

- `kinds`: from the table above only. Any other kind makes the file unreadable.
- `roots`: removal only under these. Required; no default.
- `older_than_days`: at least the user's own rule for that kind, never less.
- `max_per_run_gb`: the run stops when the next removal would pass it.
- `until`: required, at most a year ahead. After it, the policy does nothing until a
  person renews it.

A file that can't be read in full removes nothing, and the run says why.

## Who approved it

An agent with the user's shell can write any file the user can. So the file counts only
when its owner shows a person approved it:

- **Owned by root and writable by no one else** (`root:wheel`, mode `0644`), a plain file
  with one name: a link, or a second name for another file, doesn't count. Writing it
  takes `sudo`, which takes the administrator's password: that is the approval. sparekit
  run as the user reads it and can't change it, and neither can an agent running as the
  user.
- A file with any other owner or mode is shown and does nothing.
- Its hash is in every line of the log a policy run writes, so each removal says which
  policy allowed it.

## Installing one

Write the policy, then put it in place as root:

```bash
sudo install -o root -g wheel -m 644 policy.json "$HOME/Library/Application Support/sparekit/policy.json"
```

`sparekit run-policy --dry-run` says whether it counts and what it would remove. To change
it, install it again; to stop it, `sudo rm` it.

## How it runs

`sparekit run-policy`, a command of the CLI only:

1. Read the policy; if it doesn't count, say why and stop.
2. Scan the policy's roots, as a scan for a person does.
3. Keep what the scan offers and the policy allows; sort oldest first.
4. Each one: look again right before (the same recheck as a person's removal), remove it
   by its method, write the log line with `via: policy` and the policy's hash.
5. Stop at the cap, and say what was left.
6. Write a receipt: what went, what it freed as measured, what was kept and why.

`--dry-run` does 1 to 3 and says what would go. It runs from whatever the machine already
uses to run things on time (launchd, cron, the CI's own schedule); sparekit adds no timer
of its own.

**No other way in.** The MCP server has no tool that runs it, the page has no button for
it, and nothing a scan or a flag says can start it. An agent can read its receipts.

## What stays the same

Every safety rule but 7 holds as it is: ids from this scan only, the recheck right before,
the owner's own tool, what is in use or dirty is kept, one removal at a time, the log line
before the removal, and what can't be read keeps.

## Reported

Each run writes its receipt to the log like every removal: `sparekit receipt`, the page's
history and the CLI's own output say what went, by which policy, and what it freed. No
notification: on a machine no one sits at, whoever runs the command reads its output.
