Your pile is a folder of Markdown files: `~/Pile`, made the first time pile opens, or the folder the `PILE_DIR` environment variable names. Settings → Pages shows where it is and opens it in the Finder.

| Where | What |
|---|---|
| `days/` | A page for each day, such as `2026-10-14.md`, and a day's own pages, such as `2026-10-14.work.md` |
| `notes/` | Notes, made with ⌘N or from a `[[` link |
| `assets/` | Images you drop or paste into a page |
| `threads/` | Your threads with the agent, a note each |
| `agent/` | `SOUL.md` and `skills/`, which the agent reads, and `feedback.md`, the one file it writes |
| `.pile/` | pile's own: every page's history, its settings, where windows were, the state of sync |

Other folders and files are yours to make. The sidebar and the searches show them, and pile leaves them as they are.

## What pile writes in a file

A page pile makes, a day or a note, starts with a short header that the page hides: an `id` and when it was `created`, between two `---` lines. The `id` is how a page keeps its history when it's renamed or moved, and how one day written on two devices stays one page. A file pile didn't make never gets one, and a header with anything else in it, such as Obsidian's properties, stays in view. Beyond that, pile writes what you type and nothing else: bytes you didn't change stay as they were.

Images are stored once each, named after a hash of their content, such as `assets/3f2a9c0e5b7d1a46.png`, and linked with a path from the page: `![image](../assets/3f2a9c0e5b7d1a46.png)`. Only images can be dropped into a page.

## Files from elsewhere

Any Markdown or text file opens in pile: double-click it or use Open With in the Finder, drop it on pile's Dock icon, press ⌘O, or type `pile path` in a terminal (`pile ideas.md:42` opens it at line 42; `pile .` opens the folder you're in). A file in your pile opens in the main window; anything else opens in a window for its folder, where ⌘P and ⌘⇧F search that folder. A file shows in one window at a time: opening it again brings that window forward. pile adds nothing to other folders: the history of their files is kept in your pile's `.pile/`.

File → Import from Obsidian… copies an Obsidian vault into your pile, or into a new one, and never writes to the vault. Daily notes become `days/YYYY-MM-DD.md`, found from the vault's own settings, and everything else keeps its folders. The only change inside notes is to links to days whose names changed. A file the pile already has is never replaced, and the import writes a report of what it did to `notes/`.
