# sparekit — working rules

A tool that deletes files on other people's machines. One wrong rule costs someone
their work, so the safety rules in [docs/design.md](docs/design.md#safety-rules--every-module-keeps-them)
are not up for trade-offs. A change that weakens one needs the owner's explicit word.

- **This repo is public.** No machine paths, names of private projects or anything from
  the owner's private repos in code, tests, fixtures or docs. Test fixtures build their
  own throwaway git repos in a temp dir.
- **Tests never touch a real worktree.** Every test that removes something works in a
  temp dir it created.
- **Never run `sparekit remove` on this machine as a test.** Use `scan` and `--dry-run`.
- The product's background (market research, the spec in Hebrew) is in the owner's
  private ideas repo, under `sparekit/`. Don't copy it here.
- Commit messages in English.
