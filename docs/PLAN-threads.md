# Threads: conversations with the agent, anchored in your notes

Status: **Decisions so far (2026-10-14); full plan after stems.** Builds on `PLAN-stems.md` (threads are notes, and
the agent's work arrives as stems and proposals). Research: `research/threads.md`, `research/threads/delta.md`.

## Decided with Sahil (2026-10-14)

- **No Ask panel.** A conversation lives where it's about: on a span of a note, or on the spot where the caret was.
- **Floating cards**, as Plate does comments: a card under the text, with the conversation and a reply box, open
  while the caret is on its text, closed when it moves away or on Esc.
- **Start anywhere:** select text and start a thread, or start one with nothing selected; it attaches to the caret's
  spot (a margin dot, no tint) and moves with edits like any anchor. If that line is deleted, it stays as a thread
  about the page.
- **Threads are notes** (`threads/…md`): searchable, copyable, backed up, listed under their day. The raw model
  traffic stays private in `.pile/`, once per message, not once per turn.
- **One level only.** No threads within threads (Slack doesn't either); revisit later.
- **No modes.** No ask/do: one way in, and pile decides how a result arrives (an answer in the thread, a stem the
  agent owns, or a proposal).
- **Results reach your notes as diffs you choose from**, never written in by the agent: one writer per file.
- **First version sends each thread on its own.** Queued comments sent together (Delta's "N comments") come later.

## How an anchor follows the text

Kept in `.pile/` with the quoted text and a little context either side; mapped through the edit log on every edit,
and caught up when a note opens.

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

## Later (in order)
1. Proposals: the agent's changes to your notes as diffs, accepted or rejected per hunk, in the card; inline in the
   page once the editor can show text that isn't in the file.
2. Queued comments sent together; replies per comment.
3. The agent learning: skills and memory as proposals you approve; usage and corrections shown (the SPC lesson:
   models notice freely, humans ratify).
4. Sharing: export a copy; then encrypted links in your own bucket; responses as proposals.
5. One level of sub-threads.
