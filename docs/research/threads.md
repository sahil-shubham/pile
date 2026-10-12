# Threads: how you and the agent work on documents together

Research for pile, 2026-10-12. Decided with Sahil before it started: a thread has **its own view, with the diff of
what it changed**, and **Delta's comment model**: select any part of a diff, transcript or file, start typing to
leave a comment, comments queue in the thread, send them in one go. Agent edits land through pile's editor
(undoable, logged, attributed). This study answers the rest. No code; the plan comes after Sahil's decisions in §8.

| Study | What it read | Report |
|---|---|---|
| Delta | All docs at v0.19.2, release notes 0.1.1–0.19.2, Delta and Zed blog posts, fetched 2026-10-12 | [`threads/delta.md`](threads/delta.md) |
| Edit review in tools | Zed agent panel and `action_log` source (GPL, ideas only), Cursor, VS Code Copilot and Agents window, Claude Code, Codex, GitHub review, Google Docs, Word, Notion; bug reports | [`threads/edit-review.md`](threads/edit-review.md) |
| Agents in notes apps, authorship, prose diffs | Obsidian Claudian, Copilot, Agent Client, Smart Composer (source); iA Writer Authorship; Reflect, Mem, Capacities, Heptabase, Tana, Notion; CriticMarkup; a Rust word-diff probe | [`threads/notes-agents.md`](threads/notes-agents.md), [`probes/prose-diff/`](threads/probes/prose-diff/) |
| Protocol and anchors | ACP v1 and v2 spec and Rust SDK; the Claude, Codex, Gemini, pi and fx ACP adapters (source); CodeMirror mapping, Yjs/Automerge, GitHub outdated comments, W3C Web Annotation and Hypothesis re-anchoring; thread storage in Claude Code, Codex, fx, pi | [`threads/protocol-anchors.md`](threads/protocol-anchors.md) |

Clones are under `~/ref/` (zed-agent, acp-spec, acp-rust-sdk, claude-code-acp, codex-acp, gemini-cli, pi-acp, fx,
hypothesis-client, codex-rollout, similar, dissimilar, imara-diff).

---

## 1. What Delta actually does (and doesn't)

As of 0.19.2 ([delta.md](threads/delta.md)):

- **The thread is a document** with a cursor: transcript, collapsible tool summaries, inline terminals, composer at
  the end. Threads are listed in a sidebar by project, owner, time and state; the agent can search other threads.
- **Changes** has four diff bases (upstream merge base, Last Commit, **Last Turn**, a commit), a per-file **Seen**
  mark that is per person and cleared by new edits (`3/17`), and a narrative **change guide** for reviews.
- **Comments:** typing into agent output, or into a file or diff with comment mode on (⌘⌥C), creates a pending
  comment. Pending comments collect as an **"N comments" block in your draft**; they go with your next message or on
  their own; the agent's replies link back to each comment. There is no "resolve".
- **No per-hunk accept or reject.** The only revert is "Revert Conversation to Cursor", which rewinds conversation and
  files together. You change a diff by commenting, asking, or editing.
- **Anchors** point at DeltaDB edit identities, not line numbers. When the commented text is deleted, the comment
  leaves the file but stays in the thread (0.11.0).
- **Your edits during a turn** appear in the thread as "External Changes" the agent picks up between rounds; Delta
  calls its guess at who made them "a display hint, not proof".
- **No background or scheduled runs;** OS notifications and an inbox for mentions.

The comment queue is the part to copy. The review gaps (no hunk accept, revert-everything, guessed authorship) are
where pile can do better, because pile owns the editor and the log.

---

## 2. Where agent writes land

Every coding tool writes agent edits to disk first; "pending" means *not reviewed yet*, not *not written* (Zed,
Cursor, VS Code, Codex). Prose tools (Google Docs with Gemini, Notion, Copilot in Word) and Claude Code's Manual mode
hold edits as **proposals** until accepted ([edit-review.md](threads/edit-review.md) §0–§6).

Three options for pile ([protocol-anchors.md](threads/protocol-anchors.md) §3):

| | **A. Live into your file** | **B. Per-thread workspace** | **C. Proposal held in the thread** |
|---|---|---|---|
| What you see | Your page changes as the agent works; edits marked unreviewed | Nothing changes until you apply | Nothing changes until you apply |
| Who does it | Zed, Cursor, VS Code, Codex | Delta (worktree per thread) | Docs suggesting, Notion, Claude Manual |
| External ACP agents | **No**: they write the disk themselves (below) | **Yes** | Only through B |
| Background / triggered runs | Your pages change while you're away | Safe | Safe |
| Friction | None until review | One apply step | One apply step |

**External agents decide part of this.** ACP's client file methods (`fs/read_text_file`, `fs/write_text_file`) are
the only way an agent could write through pile's editor, and:
- of the five adapters read, only Gemini CLI calls them; Claude's adapter stopped at v0.18.0, Codex, pi and fx never
  do;
- ACP v2 **removes** `fs/*` and `terminal/*`; the replacement is an MCP server supplied by the client;
- shell commands write files no protocol sees.

So for any external agent, the only route that covers everything is **B**: a per-thread workspace (APFS clones, file
by file) that is the sandbox's only writable folder, with pile turning what changed into change sets you apply
([protocol-anchors.md](threads/protocol-anchors.md) §1.4, §1.8). Implementing `fs/*` and offering pile's note tools
as an MCP server improve on it but can't be relied on. Never attribute by watching `~/Pile`: you can't tell the agent
from you, iCloud or git.

**One model covers all three** ([protocol-anchors.md](threads/protocol-anchors.md) §3.4): each document a thread
touches has a **baseline** (an edit-log state) and the thread's **overlay** of changes. The thread view always diffs
overlay against baseline. **Apply** (per hunk, file, turn or all) always goes through the editor as an agent-origin
transaction tagged with thread and turn. The overlay lives in memory for pile's own agent (C) and in the cloned
workspace for external agents (B). **"Apply as it goes"** (A) is a per-thread switch on the same code, for trusted
behaviours ("tidy today's page"). Where the default sits is decision 1 in §8.

Rules whichever default wins:
- **Stale-base guard at write time.** Every agent write carries the edit-log state it read; if you changed the target
  text since, the write is refused with "re-read", not merged ([edit-review.md](threads/edit-review.md) §C.4; Zed
  `edit_session.rs:970-982`; Claude Code's exact-match rule). Protecting your edits through the prompt alone is how
  Cursor lost them (Cursor forum 158451).
- **Edit tools target the smallest span** (`old_text → new_text`); whole-file writes are reduced to minimal changes
  before they reach the editor. Paragraph-wide rewrites flood the diff and destroy comment anchors.
- **No writes into the block holding your caret** while you type there.

---

## 3. The diff, for prose

- **The hunk is a markdown block** (paragraph, list item, heading, table row, code block), aligned old to new, with a
  **word diff inside** ([edit-review.md](threads/edit-review.md) §B.2). Zed turns word diff off above 8 lines or
  512 bytes; a single paragraph line exceeds that, so don't copy the cap. Code blocks can fall back to lines.
- **Insertions tinted; deletions on hover** or as a margin "before → after", not strikethrough walls. Upwelling and
  Patchwork found per-character clutter is the main complaint about prose diffs; summaries in words and sentences,
  and short AI-written summaries of a change, read best ([notes-agents.md](threads/notes-agents.md) §3).
- **A "result only" toggle** (Word's No Markup).
- **Full context one keystroke away:** each file section expands to the whole page with hunks inline; clicking a hunk
  jumps to it. Cursor users rejected a review pane that hid the rest of the file.
- **Bases:** whole thread (default), last turn, since I last looked; per-file Seen, cleared by new changes (Delta,
  GitHub, VS Code).
- **Controls Delta lacks:** keep or discard per hunk, per file, per turn, all; every discard undoable (Zed keeps only
  the last).
- **Library:** `similar` (Apache-2.0) word diffs read best in the probe; `dissimilar` merges phrases but leaves
  fragments; none of the three detects moved text ([notes-agents.md](threads/notes-agents.md) §3.4).
- **Never persist the diff.** The worst review bugs (Cursor's ~380-file wipe; VS Code #265794, #307439, #340829) came
  from saved pending-review state replayed after restarts or edits. pile rebuilds the diff from the edit log and the
  overlay; it stores only what you kept or discarded, as log ranges.

---

## 4. The comment queue

Delta's flow, with what GitHub, VS Code's Agents window and Codex learned ([edit-review.md](threads/edit-review.md)
§E, [delta.md](threads/delta.md)):

1. **Select anywhere and type** to start a draft: in the diff (either side), the transcript, or a page with comment
   mode on. An explicit key too; Esc on an empty draft cancels.
2. **Drafts are pending and private** (GitHub "Start a review"): chips above the composer ("3 comments"), editable,
   discardable one by one or all.
3. **One send carries every draft plus your message.** Send means "do these". Batching exists so the agent doesn't
   start on the first comment before you've finished. Sending one comment immediately stays possible.
4. **What the agent receives:** a numbered list, each with a stable id, location (file, side, block), the quoted text
   with a little context, and your words; plus one ACP embedded `resource` per excerpt (Zed's `file:///abs#Lx:y`
   convention). ACP has no comment type, so this is prompt-level; pile defines the format and tests it while
   streaming (Delta's release notes show stray closing tags when it isn't).
5. **Replies link back:** the agent cites `[c3]`; pile links the reply to the comment. The agent marks each one
   addressed, answered or declined; addressed comments collapse to a gutter mark; you can resolve or reopen.
6. **A comment can be replacement text** (GitHub's suggestion block): in pile that's editing the agent's text in the
   diff and sending; applied by you, it's your edit.
7. **Comments are for the agent.** They are not notes in the page (VS Code keeps agent feedback separate from PR
   comments).

---

## 5. Anchors that survive edits

Store two anchors per comment, as GitHub does ([protocol-anchors.md](threads/protocol-anchors.md) §2.7):

```jsonc
{ "k": "comment", "id": "c_…", "thread": "01J…", "author": "user",
  "target": { "kind": "file",            // file | diff | transcript
              "doc": "01J9ZK…", "path": "days/2026-10-12.md",
              "side": "new",              // diff: new | old
              "at": { "s": 412, "h": "3b9a…" },   // edit-log state the range refers to
              "range": [1032, 1078],      // UTF-8 bytes at `at`
              "quote": { "exact": "…", "prefix": "≤32 chars", "suffix": "≤32 chars" } },
  "body": "Make this a checklist" }
```

Resolved cheapest first:
1. **Open document:** mapped through every change set (start sticks after, end sticks before, so comments never grow
   at their edges; Peritext's rule). Exact.
2. **Closed document:** replay the edit log's ops from `at` to now. Exact for everything edited in pile, across
   sessions; few systems can do this without a CRDT.
3. **After edits from outside pile:** check the quote at the mapped range; if it moved, Hypothesis-style fuzzy search
   (BSD-2) near the mapped position, **with an explicit score threshold** (Hypothesis has none in code, despite its
   doc comment; its issue #7571 shows silent mis-anchoring).
4. **Otherwise outdated:** kept, shown against the original state, which the log rebuilds exactly. Text fully removed
   shows "text removed" with the quote (Google Docs), never silently deleted (Word).

Comments on removed diff text anchor to the immutable baseline (GitHub's `side: LEFT`). Transcript entries never
change, so transcript comments anchor to `(entry, range)`. CRDT and identity anchors (Yjs, Automerge, Zed `Anchor`,
DeltaDB) are rejected: they're exact inside one editing model and blind to edits made outside it, and `~/Pile` is
edited by other tools.

---

## 6. Who wrote what, and undo

- **Attribution lives in the edit log, never in the file.** Every change carries its origin: you; an agent with
  agent or skill, thread, turn and tool; or `ext` for changes observed from outside. A **blame tint** in the page
  (by thread; hover for "written by <skill> in <thread>, turn 3") comes from replaying the log. iA Writer's
  Authorship is the only plain-text precedent: a block at the end of the file with per-author ranges and a hash,
  stripped on export, and iA asks others not to clone the format ([notes-agents.md](threads/notes-agents.md) §2).
  CriticMarkup can't span newlines and its Obsidian plugin warns it may remove text. Zed has to *guess* authorship
  and gives up on files the agent created; pile records it exactly.
- **Two undo paths.** ⌘Z in the page undoes *your* edits; agent changes enter the page's history so that your undo
  maps through them instead of undoing them (CodeMirror's `addToHistory=false`, `history.ts:71-72, 168-169`, MIT;
  `PLAN-editor.md` D6 is a port of it). Agent changes are undone from the thread: discard a hunk, revert a turn. An
  open question is whether ⌘Z right after an edit you just asked for should undo it; decide by test.
- **Revert turn N** = invert that turn's agent changes, mapped through everything after them; overlapping hunks are
  listed for a decision. Every other tool restores a whole-tree snapshot (Zed's git checkpoint, Cursor, VS Code,
  Claude `/rewind`), which overwrites your later edits or misses writes outside the tracked path; Codex removed undo
  entirely. Offer Claude's split: revert files, rewind conversation, or both.
- **Your typing inside an agent hunk stays yours.** Zed's reject writes the old rows back over that region, throwing
  your typing away (`action_log.rs:815-888`); pile removes only agent-origin text and marks irreducible overlaps as
  "mixed" for you to decide.
- **Several threads on one file:** each thread's diff counts only its own changes; another thread's edits are mapped
  through like yours, and the stale-base guard applies between threads.

---

## 7. Finding threads, background runs, storage

- **Threads list** by page touched, with an unreviewed count ("threads about this page"), plus recency and running
  state; forks and subthreads keep a parent pointer (pi's `parentSession`, Codex's `forked_from_id`).
- **Triggered and background runs are ordinary threads:** they write only through the same paths, leave changes
  unreviewed, and show a badge on the page and in an inbox with a link to that run's diff. Never auto-keep; any
  auto-apply is visible and per thread or skill (silent acceptance "severely undermines trust", Cursor forum 152233).
- **Storage:** `.pile/threads/<ulid>.jsonl` stays the record, with checksummed lines like the edit log, and new
  records `meta, baseline, turn, comment, comment_state, apply, revert`; large tool payloads in `.pile/objects/`; a
  `threads.jsonl` index by the documents each thread touched. An external agent's own session id is only for
  continuing it: agent-side stores expire (Claude Code deletes transcripts after 30 days by default).
- **The thread view is a document of events shaped like ACP v2** (message ids, tool-call upserts, an explicit
  `running | idle | requires_action` state), so pile's own agent and any ACP agent feed the same view. ACP `diff`
  blocks are shown as the agent's claim inside tool calls, never applied: Claude sends a snippet, Codex hunks, Gemini
  and pi whole files, fx nothing ([protocol-anchors.md](threads/protocol-anchors.md) §1.2).

---

## 8. Decisions for Sahil

1. **Where pile's own agent writes by default.**
   - *Proposal (C), apply when you're happy:* the page never changes under you; triggered runs are safe; one model
     with external agents; matches Delta, where work reaches your files only when you bring it in.
   - *Live (A), review after:* you watch the page change; what Zed, Cursor and VS Code do.
   - Lean: **proposal by default, "apply as it goes" per thread or per skill.** Same code either way.
2. **External agents** run in a per-thread workspace that is their only writable folder, and you apply their changes.
   (The evidence leaves no other route that covers shell writes and ACP v2.) Agree?
3. **⌘Z in the page** undoes only your edits; agent changes are undone from the thread. Agree, with the "edit I just
   asked for" case decided by testing?
4. **Comment mode in pages:** in the diff and transcript, typing on a selection always makes a comment. In a page,
   typing must still edit; Delta uses a mode toggle (⌘⌥C). A toggle, or a key that starts a comment on the selection?
5. **Blame tint:** offer it from the start (it's cheap given the log), or later?
6. **Next:** write `PLAN-threads.md` in the editor plan's style (invariants, decisions, tranches), building on
   `PLAN-editor.md`'s change model.
