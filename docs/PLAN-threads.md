# Threads: conversations with the agent, anchored in your notes

Status: **T1, T2 and T3 built (2026-10-14); in daily use next.** Builds on `PLAN-stems.md` (threads are notes; links are followed
with `gd`). Replaced the Ask panel of `PLAN-v0-ask.md`; its engine, tools, privacy rules and setup stay. Code:
`crates/pile/src/pad/thread.rs`, `crates/pile/src/thread.rs`, `crates/pile/src/agent.rs`; tests
`crates/pile/tests/threads.rs`, `crates/pile/tests/elsewhere.rs`. Research: `research/threads.md`,
`research/threads/delta.md`.

## Invariants

| # | Invariant |
|---|---|
| T-I1 | **One writer per file.** The agent writes only into its own thread note, only by inserting, through pile's editor and logged as `agent`. Your pages change only by your hand (proposals come later, and you apply them). |
| T-I2 | **Nothing is parsed back.** Who wrote what comes from the edit log; where a thread sits comes from `.pile/`. The note's text is never read for structure. |
| T-I3 | **Your caret, selection, composition and undo are yours.** Text arriving from the agent never moves them, and ⌘Z never takes it back. |
| T-I4 | **Nothing on the UI thread waits** for the disk or the network, while typing or while an answer streams. |
| T-I5 | **Privacy as in Ask:** one request builder, zero retention on OpenRouter, raw traffic private in `.pile/threads/`. |

## Decided with Sahil (2026-10-14)

- **No Ask panel.** A conversation lives where it's about: on a span of a note, or on the spot where the caret was.
- **Floating cards**, as Plate does comments: a card under the text, with the conversation and a reply box, open
  while the caret is on its text, closed when it moves away or on Esc. It opens the way an image preview does: under
  the line, over the text below (the editor can't open space between lines).
- **Start anywhere:** select text and start a thread, or start one with nothing selected; it attaches to the caret's
  spot (a margin dot, no tint) and moves with edits like any anchor. If that line is deleted, it stays as a thread
  about the page.
- **Threads are notes** (`threads/…md`): searchable, copyable, backed up, listed under their day. The raw model
  traffic stays private in `.pile/`, once per message, not once per turn.
- **The note is the conversation** (2026-10-14): you and the agent write into the note itself; the card is an
  editor on it, you reply at its end, and on ⌘↩ the agent reads the note as it is now, your edits included. Its
  answer is written into the note. Copying is ordinary selection. Format below.
- **A Threads tab in the sidebar** (beside Files and Outline): this page's threads, newest first, including those
  whose text was deleted.
- **One level only.** No threads within threads (Slack doesn't either); revisit later.
- **No modes.** No ask/do: one way in, and pile decides how a result arrives (an answer in the thread, a stem the
  agent owns, or a proposal).
- **Results reach your notes as diffs you choose from**, never written in by the agent: one writer per file.
- **First version sends each thread on its own.** Queued comments sent together (Delta's "N comments") come later.

## How an anchor follows the text

Kept in `.pile/threads/<note id>.json` with the quoted text and a little context either side. While the page is open,
every edit maps it (table below) and it's saved with the page. When a page opens, each thread is found again by its
quote: where it was if its text is still there, else the nearest place that text is, else "text removed". (Edits made
elsewhere are caught by the quote, not by replaying the log, so a quote that appears twice may land on the other one;
the plan's exact log replay is for later if that bites.)

| You do this | The thread covers |
|---|---|
| Edit before it | The same text, moved |
| Change words inside it | The changed text: it grows or shrinks |
| Type at its start or end | Unchanged; new text stays outside (Plate, CodeMirror) |
| Replace exactly the commented text | The replacement |
| Delete it | "Text removed": off the page, kept in the day's threads with the original quote |
| Edit it in another app | Found again by its quote near where it was; else "text removed" |

When the text changed after you commented, the card and the agent see both: what you commented on, and what's
there now. Known gap: one logged batch that touches two distant places looks like one replacement; the quote finds
the thread again.

## The thread note

**pile never parses it.** The only thing pile knows beyond the text is who wrote each part, and that comes from the
edit log (each change's source: your typing, or `agent`), never from markers in the text.

```markdown
> the text selected when the thread started

what should go first this week?

Start with the Bio-Hackathon writeup, because …
```

- **No markers in the text.** In pile a bar left of each line shows who wrote it (from the log). The quote is the
  only decoration pile writes, and it's never read back; delete it and nothing breaks. (A `**pile** · 15:02` line
  before each reply was tried and dropped, 2026-10-14: the bars already say it. In another app the turns read as
  plain paragraphs.)
- **What the agent gets:** the note's current text, with the parts it wrote marked from the log. The marks exist only
  in the request.
- **`.pile/` keeps only what isn't the note:** where the thread sits in the page, tool calls, raw model traffic.
- Edits made outside pile count as yours. A renamed or moved note keeps its thread by its frontmatter `id`.

## Streaming into the note while you type

Nothing waits on the disk: the agent runs on its own thread; its text arrives over a channel the UI reads once a
frame, goes into the note's editor as one edit per frame (logged as `agent`), and reaches the log and file through
the note's writer thread like typing. But the editor (gpui-base) treats every edit as the user's, so today a streamed
chunk would:

| Problem | Where |
|---|---|
| Move your caret (and drop your selection) to the end of the chunk | `replace_text_in_ranges`, `vendor/gpui-base/src/input/base/state.rs` (one cursor per edit, at its end) |
| Enter your undo history, so ⌘Z takes back the answer piece by piece, mixed with your typing (and joins an open Vim Insert group) | same function, `undo_manager` |
| End an input-method composition in progress (Japanese, dictation) | same function, `ime_marked_range.take()` |

So the first step is an **edit from elsewhere** in the editor (a vendored patch, `vendor/README.md`): text inserted
at a place without touching the caret, selections, composition or scroll; kept out of the undo history, which is
shifted past it so ⌘Z still undoes exactly your edits. Agent text in a thread note is only ever inserted (it never
deletes yours), which keeps the shifting simple. Undoing an answer is the thread's job, not ⌘Z's. The same edit
serves later for changes made outside pile while a page is open, and for proposals you accept while typing.

## Using it

| Moment | What happens |
|---|---|
| ⌘L (Vim `Space a`) with a selection | A new thread on that text: the card opens under it with the caret at the end of the new note, after the quote |
| ⌘L with no selection | A new thread on the caret's spot |
| ⌘L with the caret on a thread's text, its spot's line, or a selection exactly its text | Opens that thread's card, caret at its end (the feedback: ⌘L should go to the thread, not start another) |
| Typing in the card | Ordinary writing in the thread note: same styling, Vim, `[[`, undo |
| ⌘↩ in a thread note, in the card or opened as a page | Sends the note. The answer streams in after a blank line, with a blank line after it where the caret goes; you can keep typing. While the caret is in view, the view follows it |
| ⌘. | Stops the answer and keeps what arrived |
| Esc in the card | Back to the page (in Vim: from Normal mode, nothing pending). The card closes; the thread stays, and an answer still coming in keeps coming in |
| ⌘⌫ in the card | Deletes the thread: its note goes to the Trash (it can be put back from there), its place and record in `.pile/` go, the mark and dot go, and the caret is back in the page. The page's text is untouched. (In the card this replaces the editor's ⌘⌫, delete to the line's start) |
| A click in the page | The card closes, the setup with it: anything that puts the caret in the page does (the page's editor takes its own clicks, so this hangs on its focus, not on the click; until 2026-10-26 it never closed, `research/onboarding.md` §1.2 row 7) |
| The caret onto a thread's text, or its spot's line | Nothing opens by itself (tried 2026-10-14: a card appearing as you move reads as noise); ⌘L there opens it |
| ⌃⌘3, or the Threads tab | The page's threads, newest first: what each is about and when; ones whose text is gone say "text removed". Enter or a click opens its card |

- **In the page:** a thread's text sits on a highlighter mark in its own amber (`Palette::thread`), far in hue from
  the selection's blue: the first fill used the accent and read as a selection (2026-10-14), the underline that
  replaced it was too loud (feedback 2026-10-15). Highlights you add yourself will get colours you choose, never
  this one. The line each thread starts on has a dot left of it; text scrolled above the view has no dot.
- **In a thread note:** a bar left of each line says who wrote it, from the edit log: the agent's in the accent colour,
  yours grey, pile's own (the quote) faint. The title bar of a note opened as a page says "Thread on
  Wednesday, 14 October 2026".
- **A new note** opens with the selection quoted, nothing else; what it's about lives in `.pile/`.

- **Files:** `threads/2026-10-14 1502.md` in the pile (the day and time it started; no dots, which would make it a
  stem), made by ⌘L with its opening. ⌘P finds thread notes.
- **The first ⌘↩ without a model set up** shows the setup (OpenRouter key with a link to openrouter.ai/keys, model)
  under the note. Enter connects and puts the caret back in the note; ⌘↩ then sends. Esc leaves the setup for the
  note, the question as it was (a second Esc closes the card); closing the card drops it too, and only ⌘↩ shows it
  again. An open card is in every frame, even one where the page's rows are being laid out again (the window
  coming forward, a click): left out, it vanished until the next redraw and seemed to come and go by itself.
- The card is as wide as the column and as tall as its note plus two empty rows to write in, measured from the
  note's rows as wrapped on the frame the text changes, up to 45 % of the window. It grows as you write instead of
  scrolling; at its cap the line you write on stays two rows above the footer and the text above it moves up. It
  moves up when there's no room below.

## Build order

| Tranche | What | Acceptance |
|---|---|---|
| **T1 Edit from elsewhere** | gpui-base patch: insert text at a place without moving the caret, selections, composition or scroll; out of the undo history, which is shifted past it (Vim's open undo group too) | Headless tests: type while 500 chunks stream in before, at and after the caret, and the caret and selection stay on the same text; ⌘Z and `u` undo only your edits, in order, and redo them; a composition survives a chunk |
| **T2 The thread note** | Built. An embedded `Pad` in the card holds the note (everything the page does, without the window around it); the note made in `threads/`; ⌘L, the card, ⌘↩ sends the note with the agent's parts marked from the log, the answer streamed in as `agent`, its heading as `meta`; ⌘., Esc; setup under the note. The Ask panel, ⌘J, ⌥⌘L and ⌘⇧C removed (the session no longer keeps history between questions) | Flow tests against the fake model: answer in the file and log as `agent`, page untouched; the next question sends the note with your edit to the answer marked as yours, from the note opened as a page; typing during the stream, ⌘., ⌘Z; setup; feedback; Vim Esc; a long answer keeps the caret in view |
| **T3 Anchors and the tab** | Built. The thread's place in `.pile/`, mapped through edits, found again by quote; a highlighter mark (gpui-base text decorations) and a dot per thread; ⌘L into the thread under the caret; the Threads tab (⌃⌘3); author bars; the card fits its note and keeps room to write (2026-10-16: no flicker, no scrolling while it grows); Vim `Space a` on a Visual selection | Unit tests per row of the anchor table and for finding a quote again; a flow test: the caret onto a thread opens nothing, ⌘L there does, typing inside and before, a spot, a change made in another app while the page was away, deleted text, the tab and Enter; a flow test that the card grows without scrolling and keeps two rows under the caret |

No testing in Sahil's running pile without asking; each tranche is proven through the real window, headless.

## Later (in order)
1. Proposals: the agent's changes to your notes as diffs, accepted or rejected per hunk, in the card; inline in the
   page once the editor can show text that isn't in the file.
2. Queued comments sent together; replies per comment.
3. The agent learning: skills and memory as proposals you approve; usage and corrections shown (the SPC lesson:
   models notice freely, humans ratify).
4. Sharing: export a copy; then encrypted links in your own bucket; responses as proposals.
5. One level of sub-threads.

**With sync** (`PLAN-sync.md`, decided 2026-10-18): threads stay as built while sync is made. Answers stream on the
device that runs them and are recorded as that device's edits (`src: agent`), so thread notes sync like any note.
Deferred until threads come back up, and none of it blocked by the sync format: a writer per thread, an answer as a
concurrent branch, deleting text a thread is still writing into, a thread changing text you edited after it read
the page, and where an answer goes against your typing at the same spot.
