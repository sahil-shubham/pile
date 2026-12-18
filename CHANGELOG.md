# Changelog

What changed in each release of pile. `scripts/release.sh` turns `## Unreleased` into the release's own
section, and its text becomes the release's notes: the tag's message, the GitHub release, and what pile shows
when it offers the update.

## Unreleased

## 0.1.0 (2026-12-18)

The first release, for friends: pile for macOS 14 or later, on Apple silicon and Intel.

- One folder, `~/Pile`. Today's page is open when pile starts, in `days/`; notes go in `notes/`. They are
  plain Markdown files, and pile never rewrites a byte you didn't change.
- Nothing to save. Every keystroke is in pile's log before the file itself is written, on a write path that
  is model-checked, simulated through power cuts and partly proved.
- History to the keystroke: ⇧⌘H shows every moment of a page, to read or to restore.
- Markdown that renders as you type, with the syntax showing only where the caret is: headings, lists and
  tasks, quotes, highlighted code, tables, math and images.
- Sync if you want it, through your own Cloudflare R2 or S3 bucket, encrypted on the device. Import from
  Obsidian; snapshots to a folder you choose.
- pile updates itself from pile.quest, and only with a download whose SHA-256 and signature check out.

Not there yet: backlinks, export, diagrams and footnotes.
