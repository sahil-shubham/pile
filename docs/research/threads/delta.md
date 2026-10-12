# Delta: threads, diffs, comments, agent edits — research for pile's threads view

Researched 2026-10-12. Delta's public docs are versioned at **v0.19.2, checked Oct 9 2026** (D101, line 5). All sources
were fetched fresh today as `.md`/HTML and saved under a scratch folder (not kept; every source key maps to a public URL). Every claim carries a source key from
the table below. `[INFERENCE]` marks my reading where the sources stop. "Not documented" means I searched the full
docs, the release notes 0.1.1–0.19.2, the Delta blog and the Zed blog posts listed below and found nothing.

**Limits of this research.** Delta is distributed as binaries under an Early Access Agreement and I found no public
source. [INFERENCE: closed source.] So I could not clone or read anything into `~/ref/`. All behaviour comes from docs,
release notes and blog posts, not from running the app. I did not open Delta.app, and I did not watch any videos: the
blog posts embed screenshots only, and I found no talk transcript. The only source read is Zed's open-source `text`
crate, used to explain the anchor model DeltaDB is described as building on.

## Sources (keys used throughout)

| Key | URL |
|---|---|
| CM | https://delta.dev/docs/agents/comments |
| RS | https://delta.dev/docs/agents/review-and-sync |
| TH | https://delta.dev/docs/agents/threads |
| SA | https://delta.dev/docs/agents/subagents |
| TM | https://delta.dev/docs/agents/terminals |
| CC | https://delta.dev/docs/concepts/core-concepts |
| WT | https://delta.dev/docs/concepts/worktrees |
| DG | https://delta.dev/docs/concepts/delta-and-git |
| KB | https://delta.dev/docs/configuration/keybindings |
| ST | https://delta.dev/docs/configuration/settings |
| CT | https://delta.dev/docs/collaboration/collaborate-thread |
| PR | https://delta.dev/docs/privacy-and-security/privacy |
| D101 | https://delta.dev/docs/delta-101.md (the "product reference for AI assistants", v0.19.2) |
| RN x.y | https://delta.dev/docs/whats-in-the-latest (release notes; `#x.y.z` anchors) |
| RM | https://delta.dev/roadmap |
| HOME | https://delta.dev (homepage, including the mock thread) |
| B-WT | https://delta.dev/blog/escaping-the-tyranny-of-worktrees (Conrad Irwin, Oct 6 2026) |
| B-PLAN | https://delta.dev/blog/planning-together-in-delta (Nathan Sobo, Oct 1 2026) |
| B-DIFF | https://delta.dev/blog/the-diff-2026-09 (Joseph Lyons, Oct 7 2026) |
| Z-INTRO | https://zed.dev/blog/introducing-delta (Aug 12 2026) |
| Z-BETA | https://zed.dev/blog/delta-public-beta (Sep 16 2026) |
| Z-DB | https://zed.dev/blog/introducing-deltadb ("Software Is Made Between Commits", Jun 11 2026) |
| Z-XAN | https://zed.dev/blog/agentic-xanadu ("Xanadu Was Waiting for Agents", Sep 1 2026) |
| Z-SEQ | https://zed.dev/blog/sequoia-backs-zed (Aug 20 2025) |
| ZA | https://github.com/zed-industries/zed/blob/fa1b94c6b9d3de67741ea9de94fb30666d8ff003/crates/text/src/anchor.rs (GPL-3.0-or-later, per `crates/text/Cargo.toml` at the same commit) |

**Licences.** Delta and DeltaDB: no licence published. [INFERENCE: proprietary, so ideas only.] Zed's `text` crate
(anchors, CRDT fragments): GPL-3.0-or-later (ZA), so ideas only. Zed promised in 2025 to open-source DeltaDB
(Z-SEQ: "build it, open-source it, and offer an optional paid service"), but I found no release as of 2026-10-12.

---

## 1. Threads view

### 1.1 The thread is a document with a cursor

- Delta's central claim is that the conversation is a document, and the cursor works everywhere in it. You move
  through the thread with the same keyboard motions as in code. "When you want to respond to something, put your
  cursor on it and start typing" (Z-INTRO).
- Nothing in the thread is off limits for comments: "a line of the diff, a step in the plan, a thinking block"
  (Z-INTRO).
- Nothing is hidden either: "diffs open in full, transcripts stay whole" (Z-INTRO). In contrast, "most tools cope by
  hiding things (e.g. collapsing diffs, truncating transcripts, summarizing…)" (Z-INTRO).
- Under the hood, "A Delta thread is a live projection of its permanent structured history, recomputed rather than
  stored as a flattened document" (Z-XAN).
- `Cmd+A` inside a code block selects the code, then the message, then the whole thread (TH §Search and navigate).
- Your message history is ordinary document text:
  - You can edit an earlier sent message in place. Sending the edit discards everything after it, and the agent
    answers again (TH §Edit a sent message; D101 l.17).
  - You can edit and resend the message just above a revert notice (RN 0.9.0).

### 1.2 Composer and drafts

- The composer is the draft at the end of the thread. Its draft text is part of the thread (CT §Chat with
  collaborators).
- **Sending**:
  - `Cmd+Enter` sends and `Enter` inserts a newline. This is the default since 0.2.0; the **Send With Modifier**
    setting flips it (ST §Messages; RN 0.2.0).
  - Sending during generation stops the current response and sends the new message at once. **Cancel Generation**
    stops without sending (D101 l.110).
- **Cursor After Send** (ST §Messages): `agent_response` (the default) puts the cursor at the start of the reply;
  `next_user_message` keeps it in your next draft.
- **Composer controls** (D101 l.130; TM §Manage):
  - a model picker, remembered per thread;
  - a context meter;
  - a **Background Terminals** control beside the send controls.
- **Composer input**:
  - `Tab`/`Shift+Tab` indent and outdent ordinary text (TH §Start a thread).
  - Pasting large text attaches it as a **Pasted text** file (TH §Attach text).
  - `:` opens emoji and symbol completion (TH).
  - `@` mentions files, folders, threads and users (TH §Mention; RN 0.19.0).
  - `/` lists skills and built-in commands (D101 l.192).
- **Shared threads**:
  - Each participant has their own attributed draft. Sending submits every trailing draft under its own author,
    and the sender pays (CT §Work in a shared thread; D101 l.96).
  - "There is no way to send a message to collaborators only" (CT).

### 1.3 Message rail, tool summaries, terminals

- **Rail**: a navigation rail at the edge of the conversation has a marker per user turn.
  - `Cmd`-click a marker to bookmark that turn. Turn bookmarks persist and are visible to everyone in the thread
    (TH §Bookmark a turn; D101 l.29).
  - Rail previews show thread summaries in muted text, so human prompts stand out (RN 0.19.0).
  - Turn previews show how many comments went with each message (RN 0.17.0).
  - `Option`+scroll jumps between user turns and review events (TH).
  - `Cmd+[`/`Cmd+]` move between navigation stops, including final responses in long agent turns (TH; RN 0.9.0).
- **Tool summaries**: tool activity is grouped into expandable summaries (D101 l.19).
  - **Collapse All Tools** also folds file edits and single actions while conversation text stays visible (ST
    §Messages; RN 0.18.0).
  - The homepage mock shows a summary row reading "Thought 1 time, ran 1 search" (HOME mock thread).
  - Collapsed tool activity shows a blinking cursor while the agent streams (RN 0.19.0).
  - Thinking blocks and tool groups do not auto-collapse while your cursor is inside them (RN 0.11.0).
- **File links in tool output**: Read File, Edit File and Apply Patch blocks link to their files. `Option+Enter` on a
  line opens that location in the file pane. The same works in change-guide diffs (TH §Open files from the transcript;
  RN 0.7.0).
- **Inline terminals**:
  - `!` at the start of an empty composer line, or ``Ctrl+` ``, opens a terminal inside your draft (TM; D101 l.241).
  - Sending leaves a frozen snapshot in the message while the process keeps running. The next `!` brings back the
    same session (TM; RN 0.18.0).
  - **Background Mode** (`Cmd+Option+Z`) detaches a terminal so the next `!` opens a new one (TM).
  - Shell code blocks offer **Prefill Terminal**, which fills a terminal without executing the code (D101 l.243).

### 1.4 Layout around the thread

- **Left sidebar**: the thread list (TH §Organize).
- **Centre**: the thread.
- **Right sidebar**: the file pane and the project panel (D101 l.209).
  - The file pane shows files the agent touched or you opened.
  - The project panel is the worktree file tree.
  - Markdown opens rendered, with a pencil toggle for source "without losing edits or undo history" (D101 l.211).
- **Review drawer**: the **Changes** tab is the default panel (RS §Review the agent's work; RN 0.2.0).
- **Thread header** (RS; CT §Share):
  - share icon;
  - eye button (**Reviews**);
  - merge icon (**Land**);
  - avatars with verdict badges.
- `Cmd+?` toggles focus between the thread and the file pane (KB).
- A thread restores its open file, diff, subthread and subagent tabs across restarts (D101 l.15; RN 0.17.0).

### 1.5 Listing and finding threads again

- **Titles**: auto-generated. Since 0.17.0 the title uses an initial Markdown heading and accounts for delivered
  comments and tool activity (D101 l.21; RN 0.17.0). Rename with `F2` or a double-click (D101 l.21).
- **Sidebar organisation** (TH §Organize; D101 l.31):
  - Group by Project, Time, State or Owner.
  - Sort by Creation Time, Last Prompted or Manual.
  - Older threads are grouped by month.
  - A **Subthreads** filter (Plain, Reviews, Land, Subagents) shows the six newest children, then "Show N more".
- **Marking threads**:
  - Pin: `Cmd+Option+P` (TH).
  - Bookmark: `Cmd+D`; bookmarks survive archiving; view them with `Cmd+Option+B` (TH; B-DIFF).
  - Colours are local-only and inherited by children (TH).
  - Unread toggle: `Cmd+Shift+U` (D101 l.25).
- **Search**:
  - `Cmd+K` searches commands and threads together. **Recent Threads** ranks by when you last *prompted* a thread,
    not by when you opened it (TH §Search; RN 0.12.0).
  - `Cmd+T` (Go to Thread) includes archived threads (TH §Archive).
  - `Ctrl+Tab` cycles recently viewed threads (D101 l.263).
  - `Cmd+F` searches the rendered thread text, ignoring Markdown punctuation (TH).
- **Resume flow**: Go to Thread, then the Changes tab "to see where you left off", or "ask the agent for a summary".
  Rename the thread to the feature or issue name so it is easier to find (TH §Resume work on a feature).
- **Archive**: `Cmd+W` hides a thread without deleting it; `Cmd+Shift+T` reopens it (TH §Archive).
  - Archiving a parent archives its subthreads (D101 l.33).
  - Delta purges an archived synced thread's local history after three days and re-downloads it on open (TH).
- **The agent's thread-search tool**:
  - Agents "can now inspect previous Delta threads" (RN 0.6.0).
  - "The agent can also search your other threads and read their transcripts with a tool, so a request can carry
    content from pa[st threads]" (PR §model requests).
  - The `@` picker shows threads with parent–child relationships and excludes archived ones (RN 0.19.0).

### 1.6 Subthreads, subagents, forking

- **Subthread** (`Cmd+Shift+Enter`, or `/subthread` for a blank one) (TH §Send a message to a subthread):
  - It sends the draft into a new child thread that inherits the parent conversation as background.
  - Its worktrees start as copies of the parent's, then both "advance independently; file changes do not sync
    automatically in either direction".
  - To bring edits back, ask the parent agent to merge.
  - No nested subthreads.
  - The parent keeps a read-only **Route to subthread** row (D101 l.122).
  - Children link back to the point where they forked (TH; RN 0.17.0).
  - `Cmd+J` lists children; `Cmd+Option+U` returns to the parent (TH).
- **Subagents** (SA §Profiles, §Access):
  - The agent spawns them with one of three profiles:
    - **Worker**: full tools.
    - **Scout**: information gathering.
    - **Reviewer**: checks existing changes.
  - Worker and Reviewer use isolated copies whose edits "merge back automatically on successful completion. Failed
    isolated work does not merge back."
  - Scout shares the parent's checkout live.
  - At most 4 per thread and 8 overall by default (ST §Subagents).
  - Statuses: Queued, Running, Waiting to sync, Failed (SA §Follow their work).
  - `Escape` in a focused subagent stops it (KB).
- **Forking**:
  - There is no fork command in the UI.
  - You ask the agent to fork a thread by ID or link. The fork starts from that thread's recorded conversation and
    worktree state and does not merge back automatically (TH §Ask the agent to start or fork a thread).
  - "Conversation branching" is on the roadmap as **Up Next** (RM).
- **Cross-thread messages**: an agent can message another thread via `@thread`, which shows as **Sent Agent Message**
  and **Received Agent Message** events. "Sending a message does not merge file changes between threads"
  (TH §Send information).

### 1.7 Revert: conversation and files rewind together

- **Edit > Revert Conversation to Cursor**: put the cursor at the point to return to, then confirm. It "restores
  attached Delta worktrees that still match that point; worktrees that now use a different checkout are left
  unchanged" (TH §Revert a conversation).
- Messages kept after the revert stay in sent history, not drafts (TH; RN 0.8.0).
- Core concept: "The conversation and the thread's project files rewind together. In a chat app, history is
  messages. In Delta, history can include messages and edits" (CC).
- No commit is involved: DeltaDB records each edit, which is why revert works mid-turn (DG §What Delta records).
- The homepage lists "Revert to any edit in a thread" (HOME).
- There is no word "checkpoint" in the UX. The revert point is simply where the cursor is in the transcript.

### 1.8 Sharing

- **Share** (`Cmd+Shift+S`) has three access levels: invited only, organisation, or anyone with the link (CT).
- **Copy Link to Selection** links to a passage in a thread, file or diff, or to a comment. The recipient sees the
  passage in focus with the rest of the thread dimmed (CT; B-DIFF; RN 0.19.0).
- **Follow** a collaborator across the conversation, diffs, files and subthreads (CT).

---

## 2. Changes and the diff

### 2.1 Diff bases

The **Changes** tab selector offers these comparisons (RS §Review the agent's work):

| Base | Shows |
|---|---|
| Upstream ref (e.g. `origin/main`) | changes since the merge base with that ref |
| **Last Commit** | uncommitted changes |
| **Last Turn** | edits since the agent's last turn started |
| a commit opened from the thread | that commit |

- **Default Diff Base** setting: `branch` (default), `uncommitted` or `last_turn` (ST §Changes).
- Last Turn "includes the complete agent turn until your next message, even when automatic compaction occurs during
  the turn" (RS; RN 0.6.0). Last Turn shipped in 0.1.1 (RN 0.1.1).
- The branch diff's merge base is recorded and shared, so every collaborator compares against the same base, even on
  the web (RS; RN 0.6.0).
- Commit diffs link to the shared thread that produced the commit (RN 0.7.0).
- **Last Turn is the pure-DeltaDB base.** Branch and Last Commit are git baselines; Last Turn is the worktree's state
  when the agent's turn started (ST §Changes), and no commit records that state. [INFERENCE: DeltaDB's per-delta
  history is what makes this base possible.]

### 2.2 Seen marks and review progress

- Each file header has a **Seen** checkbox (RS):
  - Marking a file seen folds it.
  - New edits to the file clear the mark.
  - Seen state is per person and synced across machines.
- **Shortcuts**: `Cmd+Option+Y` toggles Seen; `Cmd+[`/`Cmd+]` move between files (RS).
- **Progress**: the header shows `3/17` (RS; RN 0.18.0), and seen files show a grey diffstat (RN 0.19.0).
- **Display Options**: Collapse/Expand All Files (`Shift+Tab`) and Mark All Seen/Unseen (`Cmd+Shift+Y`) (RS).
- Jumping from a thread comment to its diff target unfolds the file even if it was marked Seen (RN 0.6.0).

### 2.3 Change guide (narrative review)

- A review thread opens by asking the agent for a **change guide**: "a structured walkthrough of the change in the
  order that explains it best, with focused inline diffs, rather than a file-by-file listing" (RS §What the review
  thread contains).
- It is also available standalone as `/change-guide` (RN 0.6.0).
- **Content**:
  - Guides present the author's intent and user-visible outcomes (RN 0.7.0).
  - They focus on what remains unmerged (RS).
  - A second review notes what changed since the last verdict, e.g. "Retry backoff fix (added tests)" (RS; RN 0.7.0).
- **Format**: it is structured markup the app renders. When the agent writes a guide Delta can't display, the agent
  rewrites it automatically "instead of leaving raw markup in the thread" (RN 0.18.0); there were also "Could not
  attach change guide metadata" errors (RN 0.18.0). [INFERENCE: the agent emits a tagged format that Delta parses
  into diff excerpts.]
- **Reading it**: `Option+Enter` in a guide diff opens the file location (TH; RN 0.7.0), and the guide is commentable
  like any thread text (RS §Review and submit).

### 2.4 How diffs render

- **Colours and markers**: **Diff Colors** `green_red` or `blue_orange`, and **Diff Markers** `+`/`−` (ST §Appearance).
- **Search**: `Cmd+F` searches across every file in the comparison, and finds rendered Markdown text too (RS).
- **Other features**: symbol breadcrumbs (RN 0.17.0), clickable URLs (RN 0.18.0), middle-click autoscroll
  (RN 0.7.0).
- **Unified vs split, word-level highlighting: not documented.** The release notes mention horizontal scrolling over
  `+`/`−` signs (RN 0.19.0) but no split view and no intra-line highlighting. [INFERENCE: unified, line-level only.]
- **Tool-call diffs**: Edit File and Apply Patch blocks render diffs inline in the transcript (RN 0.6.0 "Indent
  guides in tool-call diffs"; TH §Open files).

### 2.5 Per-hunk accept or reject, and revert: still absent (checked through 0.19.2, Oct 9 2026)

- **No hunk accept/reject or per-file revert exists.** I searched for "hunk", "accept", "reject", "stage" and
  "revert" across all release notes and docs. Nothing describes accepting or rejecting a hunk, or reverting a file
  or hunk, in the Changes tab.
- **The only revert** is **Revert Conversation to Cursor**, which works on whole turns and all files (TH §Revert).
- **"Discard Changes" / "Discard Local Changes" are sync recovery, not review.** They appear in the notes for
  0.6.0, 0.10.0 and 0.12.0 and refer to throwing away *local changes rejected by sync* ("Discard Changes now
  succeeds on a thread whose local changes were rejected", RN 0.6.0).
- **Delta's way to change a diff is to talk.** Leave comments or ask for revisions; "you don't reconstruct intent
  from a diff. You ask the agent to explain it or fix it" (Z-INTRO; RS §Review the agent's work).
- **Direct editing is possible.** Turn off comment mode in a file tab and type in the file (CM).

### 2.6 Land, pull and push

- **Land Changes** (merge icon, `Cmd+L`) (RS §Land changes; D101 l.203):
  - It opens a dedicated **Land subthread** that runs a project skill marked `metadata.delta-action: land`.
  - With several eligible skills, you pick one explicitly through the slash menu.
  - With none, the agent offers to write one, with your approval.
  - A result card (landed? branch, commit, CI status) appears in both the Land thread and the parent.
  - Not available in the browser.
- **Pull Changes**: applies a review verdict's snapshot of the review agent's edits to the parent, "not later edits".
  After use the button reads **Changes Pulled** (RS §Review and submit).
- **Merging related worktrees**: you can ask the agent to merge selected worktrees from the same thread family (the
  top-level thread, its subthreads and forks). It brings file changes only, not conversations (RS §Merge selected
  worktrees).
- **Bringing work out** (DG §How work comes back out; RS §Bring changes in):
  1. **In place**: the thread adopts your folder.
  2. **`git push local <branch>`**: a clean checkout updates in place, and git rejects a push that would overwrite
     uncommitted edits.
  3. **Push to `origin`** and open a PR, with an "Open in Delta" link.
  4. **Copy files out** of the managed checkout.
- **Check remote**: reports Up to date, Ahead, Behind or Diverged (RS §Check the remote branch).

### 2.7 Conflicts with the user's own edits

- **Isolation is the default answer.** "With a managed checkout, none of this touches your project folder" (RS).
- **When you work in the same files**:
  - With **Existing Local Checkout**, threads are not isolated, "and agents running at the same time can modify the
    same files" (WT §Using the local clone).
  - Within a thread's worktree, DeltaDB "embeds conflict-free replicated worktrees, many people and agents can edit
    the same files at once" (Z-DB).
  - Concurrent merges on two machines were fixed so they no longer lose or duplicate text when the merge has no
    conflicts (RN 0.19.0).
- **Git-level merges**: "Merge conflicts remain merge conflicts, though luckily agents don't seem to mind them"
  (B-WT).
- **No conflict-resolution UI is documented.** Failed pulls tell you to "check the parent's files before trying
  again" (RS).

---

## 3. Comments

### 3.1 "Select and start typing" in each surface

- **Transcript**: "Click in the output or select a passage, then start typing. Delta creates a draft comment at the
  cursor or around the selection instead of changing the agent's response." The explicit command is **Edit >
  Comment on Selection**, `Cmd+Option+M` (CM §Add a comment).
  - Agent output is read-only, so typing there can only mean "comment".
  - Typing on your *own* sent message also comments: "select a span of text in your own message or the agent's" (CM).
- **Cursor with no selection — what gets anchored** (from release notes):
  - a whole paragraph when the cursor is at the end of a formatted paragraph (RN 0.9.0);
  - a whole table cell when typing at its start or end (RN 0.18.0);
  - only the `if` condition rather than the whole `if` expression (RN 0.7.0).
  - [INFERENCE: a cursor-only comment expands to the nearest syntactic or rendered unit.]
- **Files and diffs**: "select code and start typing: comment mode is on by default, so typing creates a comment
  rather than editing the file". You can also use `Cmd+Option+M` or right-click **Comment** (CM §Comment on files and
  diffs). In comment mode the file shows a read-only cursor while the comment text stays editable (RN 0.6.0).
- **Comment-mode toggle**: a speech-bubble button in the file toolbar. Filled means typing comments; outlined means
  typing edits the file. Shortcut `Cmd+Option+C`. The choice is global across threads and persists (CM; RN 0.9.0).
- **Other targets**: review event cards accept comments (RN 0.10.0); so do mobile selections (RN 0.7.0, 0.18.0).
- **Replies**:
  - Typing inside a *delivered* comment starts a reply, even on your own comment.
  - Typing in your own *pending* comment edits it.
  - Typing inside someone else's comment replies (CM; RN 0.1.1).
  - `Cmd+Option+M` inside a comment starts a reply (RN 0.18.0).
- **Cancel and recover drafts**: `Escape` cancels a draft comment, and undo brings it back with its text and cursor
  (RN 0.11.0). Empty drafts disappear when the cursor leaves them (RN 0.19.0).

### 3.2 Pending comments before send

- "Comments you write are pending until you next submit: they are delivered together with your message… You can also
  submit comments on their own, without a message" (CM §When comments reach the agent).
- **The pending summary**: an "N comments" header appears *in your draft message* as soon as a comment has text. It
  stays put while you type below it, keeps your avatar, and is reachable with the cursor while staying read-only
  (RN 0.6.0).
- **Each pending item** shows the selected file text and line number (RN 0.6.0), the first non-empty selected line
  (RN 0.6.0), and a fading long excerpt (RN 0.6.0).
- **Working in the summary**:
  - Reply directly in the pending summary (CM; RN 0.12.0).
  - Click a filename to open the file at the comment (CM; RN 0.17.0).
  - `Option+Enter` jumps from the summary to the comment itself (CM).
- **Comments-only messages**: a submitted comments-only message can be reopened for editing by typing on its "N
  comments" heading (RN 0.19.0).
- **In shared threads**:
  - Pending comments stay attached to the draft where they were created (RN 0.14.0).
  - A comment someone is still writing waits for a later send instead of going out half-finished (RN 0.19.0).

### 3.3 Send with the next message, or alone

- Comments go **with your next message**, or **alone** (CM).
- From a file or diff comment, the send key (`Cmd+Enter`) "delivers it without returning to the composer" (CM §Comment
  on files and diffs).
- After delivery, file and diff comments collapse into gutter indicators. `Cmd+Shift+M` reopens one;
  `Cmd+Option+V` hides or shows all of them in that tab (CM).

### 3.4 How comments reach the agent (the prompt format)

**No format is documented.** What the sources establish:

- The agent "treats comments as feedback aimed at the exact passage it's attached to: a question to answer, a problem
  to fix, or a review note to act on" (CM §How the agent responds).
- The payload includes the full selected text: "Comments on long transcript selections now give agents the complete
  selected text" (RN 0.6.0).
- File and diff comments carry the highlighted range: "Agents more accurately target highlighted text when responding
  to file and diff comments" (RN 0.18.0).
- The agent sees the author: "The agent sees who wrote each message and comment" (CT).
- Model requests include "collaborator messages and comments" (PR).
- **Replies are tagged markup.**
  - "Agent replies to comments no longer briefly show partial closing tags while streaming" (RN 0.19.0).
  - "Agent comment replies no longer show a stray closing tag" (RN 0.11.0).
  - "Older agent replies no longer show clickable reply chips; their original tag and answer text remain visible"
    (RN 0.9.0).
  - [INFERENCE: each comment is serialised with an id, author, target (transcript span or file path + range) and
    quoted text. The agent answers inside a tag that names the comment id, and Delta parses the tag to link the
    reply.]

### 3.5 Agent replies linked back

- "When the agent replies, its answer is linked back to your comment, so you can jump between the annotation and the
  response" (CM).
- Replies appear beside the response while it is still streaming (CM; RN 0.7.0).
- Hovering a **View Reply** checkmark shows an arrow that jumps to the reply (RN 0.10.0).
- Agent replies open with a reply icon, and answered follow-up exchanges fold behind a comment count (RN 0.6.0).
- Empty agent replies still show the comment they reference (RN 0.11.0).
- On mobile there are jump-to-reply and jump-to-context buttons (RN 0.18.0).

### 3.6 Resolving

- **Not documented.** No "resolve" action appears in the docs or release notes. The only near match is "verdict
  summaries now describe the review's final outcomes instead of already-resolved requests" (RN 0.17.0).
- Delta's substitutes:
  - a reply (the View Reply checkmark);
  - collapse into gutter indicators after delivery;
  - hiding delivered comments (`Cmd+Option+V`).

### 3.7 How anchors survive later edits (DeltaDB)

**What is documented:**

- "Each delta has a stable identity, so a reference anchors to a change rather than a line number and survives as the
  code moves" (HOME).
- "Because every reference is anchored to a delta instead of a line number, it survives as the code moves underneath
  it. From any line in a past conversation, you can jump to that code as it stands now or as it stood the moment the
  agent wrote it" (Z-DB).
- "On screen, a file still looks like a one-dimensional string of characters but underneath, DeltaDB represents it as
  fragments with stable identities. Those identities let us create anchors: references to spans that can still be
  resolved after surrounding code changes. A line number can express where text appears in one snapshot, while an
  anchor preserves which span we mean across snapshots" (Z-XAN).
- **Naming**: "Every operation by every human and agent is named by an actor plus a Lamport timestamp, forever." A
  state between commits is named by "the Git commit it descends from and the set of actor-and-timestamp delta IDs
  applied above it" (Z-XAN).
- **Provenance**: "the causal metadata… like which operation produced each fragment and what prior state it built on"
  is preserved (Z-XAN).
- **Permalinks**: "character-level permalinks that survive any code transformation" (Z-SEQ, 2025 plan).
- **Deleted text**: "Comments on deleted text no longer appear attached to replacement text in file views, while
  remaining available in the thread transcript" (RN 0.11.0). So when the anchored span is deleted, the comment
  detaches from the file view rather than jumping to the new text, and it lives on in the transcript.

**The mechanism, via Zed's open-source text CRDT (GPL; ideas only).** Zed's `text::Anchor` is "a timestamped
position in a buffer". It stores three things (ZA lines 8–28):

- the Lamport timestamp (replica id + sequence) "of the operation that inserted the text in which this anchor is
  located";
- the byte `offset` into that insertion;
- a `bias` ("stays attached to the character before or after").

Resolving an anchor means finding the fragment that insertion became and adding the offset. Edits elsewhere never
invalidate it. If the anchored text is deleted, the fragment becomes invisible and the anchor resolves to the
deletion point. [INFERENCE: DeltaDB's "fragments with stable identities" (Z-XAN) are this same design lifted to
worktree scale. That explains the 0.11.0 deleted-text behaviour: Delta can tell an anchor that now sits on a
tombstone and declines to re-attach it.]

### 3.8 Comment display in collaboration

- Concurrent comments on the same target merge into one conversation (RN 0.12.0).
- Three or more authors collapse into one avatar plus a count (RN 0.8.0).
- `@`-mentions in comments notify the mentioned person's Inbox (RN 0.19.0; CT §Mention someone).

---

## 4. Agent edits

### 4.1 Worktree isolation per thread

- **Each thread gets a Delta worktree**: project files plus history in DeltaDB. On a machine it is materialised as a
  **checkout** (WT).
  - The default is **Isolated Delta Worktree**; the alternatives are **Existing Local Checkout** and **Existing Git
    Worktree**. The choice is locked once the agent uses the project (WT §Using the local clone; B-DIFF).
- **Not git worktrees**: managed checkouts avoid the one-branch-one-worktree limit, and each has its own cheap git
  clone (WT note; B-WT).
- **Durability**: "the thread and its recorded work are durable; the checkout is temporary". Checkouts are removed
  on archive and re-created on open (B-WT; WT §Checkouts).
- **Where new threads start**: they fetch the remote and start from its default branch (WT §Where new threads start).
- **Two representations of the same worktree** (DG §Open a project):
  - The agent's file tools can edit DeltaDB's shared file representation directly.
  - Terminal tools run in the checkout.
  - Delta keeps both in sync.

### 4.2 How edits reach the user's files

- Edits reach your files only through the paths in §2.6: adopt the folder, push to `local`, push to `origin`, or copy
  out (DG §How work comes back out).
- "Committing is not the step that brings work to you; pushing to `local` or your source remote is" (RS).

### 4.3 User edits during a running turn

- **You can edit while the agent works.** Every participant can "edit files" (CT §Work in a shared thread), and
  file tabs edit directly when comment mode is off (CM).
- **Edits from outside the agent's file tools become External Changes reports in the conversation.** "File edits
  made through terminal scripts can appear as navigable diffs in the conversation's external-change reports… Delta
  uses nearby file-editing commands as a display hint, not proof of who made the change" (D101 l.251).
  - Binary files, lockfiles and oversized files are reported by path only (D101 l.251).
- **The agent is told about them between rounds.**
  - "The typing indicator now remains visible while an agent processes external changes between response rounds"
    (RN 0.6.0).
  - "The agent activity cursor now remains visible after external changes and other context updates while the agent
    is still running" (RN 0.19.0).
  - [INFERENCE: between model calls in a turn, Delta diffs the checkout against what DeltaDB expects, records the
    difference as deltas, and injects an External Changes report into the agent's context.]
- **Steering mid-turn**: sending a message stops the response and sends the new one (D101 l.110).
- **Review mid-turn**: "You can review and comment on anyone's work, agent or collaborator, in the middle of a turn"
  (DG §What Delta records).

### 4.4 The Last Turn diff

- It shows edits since the agent's last turn started, through to your next message (§2.1; RS; ST).

### 4.5 Attribution

- "Each delta records who made the change and where it belongs in the thread's history" (DG §What is a delta).
- "DeltaDB records each edit, from each person and the agent, in the order it is made" (DG).
- Operations are named by actor + Lamport timestamp (Z-XAN).
- **Vision**: "From any line of code, you can find the conversation that produced it and every conversation that has
  touched it since" (Z-DB).
  - **Not documented as shipped UI.** The docs offer no blame or "who wrote this" view.
  - Shipped: commit diffs link to the producing thread (RN 0.7.0) and PRs get "Open in Delta" links (ST §Rules).
  - Planned: "Repository-level context" and "Graph view" are Up Next (RM).
- **External changes are attributed only loosely**: "a display hint, not proof of who made the change" (D101 l.251).

---

## 5. Background and triggered work, notifications, inbox, reviews

- **Triggered or scheduled runs: not documented.**
  - No cron, hook or event-triggered agent runs.
  - Agents can start other top-level threads and message them (B-DIFF; TH). [INFERENCE: this is orchestration within
    a turn, not triggers.]
  - **Cloud Runner** (a Local/Cloud selector per turn) is staff-only in v0.19.2 (D101 l.82).
  - "Remote runtime" is In Progress on the roadmap (RM).
  - A Zed post claims "Move your work to a cloud runner, close your laptop, and the agent keeps going" (Z-INTRO).
- **Background execution today**:
  - Threads run in parallel (TH §Thread lifecycle).
  - Inactive threads keep running with limited memory (RN 0.7.0).
  - `delta daemon start` runs the app without a window (D101 l.288).
  - Keep Computer Awake (ST §Notifications).
  - Background terminals (TM).
- **Notifications**:
  - OS notifications when "something needs your attention, such as an agent finishing while Delta is in the
    background"; an optional completion sound (ST §Notifications).
  - Notifications preview the agent's final response (RN 0.10.0).
  - No completion notification while subagents still work (RN 0.11.0).
  - Unread indicators propagate to collapsed parents (RN 0.14.0).
- **Inbox** (`Cmd+Shift+J`):
  - It lists mentions and thread invitations, with Unread/All filters and Mark All As Read (D101 l.98; RN 0.19.0).
  - A mention notifies when the name is *chosen in the picker*, before sending (CT §Mention someone).
- **Reviews**:
  - **Start**: the eye button (**Reviews**) in the header lists existing reviews and **Start Review**; also `/review`
    or `Cmd+Shift+R` (RS §Start a review).
  - **Isolation**: the review thread works in "separate, forked Delta worktrees" (RS).
  - **Verdict**: **Submit Review** → **Approve** or **Request Changes**, or `/approve` / `/request-changes` in any
    thread (RS).
  - **Badge**: the verdict posts into the parent, and "the reviewer's avatar in the parent's header shows an approved
    or changes-requested badge". Resubmitting updates it; earlier verdicts stay in history (RS).
  - **Pull**: **Pull Changes** sits on the verdict (§2.6).
  - **Access**: reviews follow the parent's sharing (RS §Share a review).
  - "Tag a teammate… to ask for a review" via @mentions is In Progress (RM).

---

## 6. Keyboard map (macOS defaults; Delta has no rebinding yet, KB §Custom keybindings)

| Area | Action | Key | Source |
|---|---|---|---|
| Thread | Send | `Cmd+Enter` (`Enter` = newline) | KB, ST |
| Thread | Send to new subthread | `Cmd+Shift+Enter` | KB, TH |
| Thread | Open link/file under cursor (tool output, guide diff, comment summary) | `Option+Enter` | KB, TH, CM |
| Thread | Next/prev navigation stop | `Cmd+]` / `Cmd+[` | TH |
| Thread | Jump by user turn | `Option`+scroll | TH |
| Thread | Bookmark a turn | `Cmd`-click rail marker | TH |
| Thread | Expand selection: code → message → thread | `Cmd+A` | TH |
| Thread | Cycle cursor centre/top/bottom | `Ctrl+L` | KB |
| Thread | Search thread | `Cmd+F`, `Cmd+G`/`Cmd+Shift+G` | KB |
| Thread | Inline terminal | `` Ctrl+` `` or `!` on empty line | KB, TM |
| Thread | Terminal background mode | `Cmd+Option+Z` | KB |
| Thread | Revert Conversation to Cursor | menu only (Edit) | TH |
| Comments | Comment on selection / reply inside a comment | `Cmd+Option+M` | KB, RN 0.18.0 |
| Comments | Toggle comment mode in a file tab | `Cmd+Option+C` | KB |
| Comments | Open/close delivered comment | `Cmd+Shift+M` | KB |
| Comments | Show/hide comments in Files/Changes | `Cmd+Option+V` | KB |
| Comments | Send comment (from file/diff) | `Cmd+Enter` | CM |
| Comments | Jump from summary to comment | `Option+Enter` | CM |
| Diff | Open Review Changes | `Option+Shift+D` | KB, RS |
| Diff | Toggle Seen / mark all | `Cmd+Option+Y` / `Cmd+Shift+Y` | RS |
| Diff | Collapse/expand all files | `Shift+Tab` | RS |
| Diff | Next/prev file | `Cmd+]` / `Cmd+[` | RS |
| Diff | Search diff | `Cmd+F`, `Cmd+G` | RS |
| Review | Start review thread | `Cmd+Shift+R` (`/review`) | KB, RS |
| Land | Land Changes | `Cmd+L` | D101 l.203 |
| Threads | Command palette (commands+threads) / commands only | `Cmd+K` / `Cmd+Shift+P` | KB |
| Threads | Ask Delta (natural-language mode) | `Tab` in palette | KB |
| Threads | Go to Thread (incl. archived) | `Cmd+T` | KB |
| Threads | MRU thread | `Ctrl+Tab` | D101 l.263 |
| Threads | New thread | `Cmd+N` | B-WT |
| Threads | Pin / bookmark / bookmarks view | `Cmd+Option+P` / `Cmd+D` / `Cmd+Option+B` | KB |
| Threads | Toggle unread | `Cmd+Shift+U` | D101 l.25 |
| Threads | Rename | `F2` | D101 l.21 |
| Threads | Archive / reopen archived | `Cmd+W` / `Cmd+Shift+T` | KB |
| Threads | Thread history | `Cmd+Y` | KB |
| Threads | Subthreads picker / to parent / focus parent | `Cmd+J` / `Cmd+Option+U` / `Cmd+1` | KB |
| Threads | Stop focused subagent | `Escape` | KB |
| Panes | Thread ↔ file pane focus | `Cmd+?` | KB |
| Panes | Prev/next file tab | `Cmd+Option+Left/Right` | KB |
| Panes | Toggle right sidebar | `Cmd+R` | RN 0.19.0 |
| Share | Share / copy link (to selection in files/diffs) | `Cmd+Shift+S` / `Cmd+Option+L` | KB, RN 0.19.0 |
| Share | Follow next collaborator | `Ctrl+Option+Cmd+F` | KB |
| Inbox | Open Inbox | `Cmd+Shift+J` | D101 l.98 |
| Help | Live keymap | `Cmd+/` | KB |

**Collision.** `Cmd+Option+C` is listed both as "Toggle comment mode in a file tab" (KB) and as Edit > **Copy Thread
Content** (D101 l.270). [INFERENCE: which one fires depends on focus, file tab vs thread.]

---

## 7. Delta flows step by step

1. **Start a thread.**
   - `Cmd+N` creates an isolated thread (B-WT); **New Empty Thread** creates one without a project (TH).
   - Before the first message, choose **Work In**: Isolated Delta Worktree (the default), Existing Local Checkout or
     Existing Git Worktree. The choice is locked afterwards (WT).
   - An isolated thread fetches the remote and starts from the default branch. `.agents/prepare` runs in the new
     checkout (WT).
2. **Write and send.**
   - Type the request in the composer at the end of the thread. `@` mentions files, threads or people; `/` invokes
     skills (TH; D101 l.192).
   - `Cmd+Enter` sends; `Cmd+Shift+Enter` sends into a subthread instead (KB).
3. **Agent works.**
   - Tool calls appear as collapsible summaries. File edits show as Edit File / Apply Patch blocks with inline diffs
     and file links (D101 l.19; TH §Open files).
   - The agent may spawn Worker, Scout or Reviewer subagents, which appear nested in the sidebar (SA).
   - Edits land in the thread's Delta worktree, not your folder (RS).
4. **You steer mid-turn** (optional).
   - Comment on a live passage; review mid-turn is supported (DG).
   - Or send a new message, which stops the current response (D101 l.110).
   - Your own file edits, and terminal edits, reach the agent as External Changes reports between rounds (D101 l.251;
     RN 0.6.0, 0.19.0).
5. **Turn ends.**
   - If Delta is in the background, an OS notification previews the final response (ST; RN 0.10.0).
6. **Review the diff.**
   - `Option+Shift+D` opens Changes. Choose **Last Turn** to see just this turn, or the branch base for everything
     (RS).
   - Walk the files with `Cmd+]`/`Cmd+[` and mark each Seen with `Cmd+Option+Y`. The header counts `n/N`; a new edit
     to a file un-Sees it (RS).
   - For a guided read, start a review (`Cmd+Shift+R`). The agent writes a change guide in a separate review thread
     with forked worktrees (RS).
7. **Queue comments.**
   - In the diff or a file tab (comment mode on), select code and type. In the transcript, select or click and type
     (CM).
   - Each comment is pending. An "N comments" summary appears at the top of your draft with excerpts and line numbers
     (RN 0.6.0).
   - Keep adding comments across transcript, files and diff; edit any of them in the summary (CM; RN 0.12.0).
8. **Send them all.**
   - `Cmd+Enter` in the composer sends the draft with every pending comment, or the comments alone (CM).
   - Sending from inside a file or diff comment delivers without returning to the composer (CM).
   - The agent addresses each comment in its reply. Each answer links back to its comment and appears while
     streaming (CM).
   - Delivered code comments collapse to gutter indicators (CM).
9. **Iterate or revert.**
   - To undo a bad direction, put the cursor at the earlier point, then **Edit > Revert Conversation to Cursor** and
     confirm. Conversation and worktree rewind together (TH).
   - Or edit an earlier message and resend, which discards everything after it (TH).
10. **Verdict.**
    - In a review thread, **Submit Review** → Approve or Request Changes. A badge appears on your avatar in the
      parent (RS).
    - If the review agent made fixes, **Pull Changes** on the verdict applies that snapshot to the parent (RS).
11. **Land or bring in.**
    - **Land Changes** (`Cmd+L`) runs the project's land skill in a Land subthread and posts a result card with
      branch, commit and CI (RS; D101 l.203).
    - Or `git push local <branch>` / push to `origin` and open a PR (RS §Bring changes in).
12. **Find it again later.**
    - `Cmd+T` (includes archived), `Cmd+K` Recent Threads ranked by last prompted, bookmarks (`Cmd+D`), pins (TH).
    - `Cmd+W` archives; the checkout is removed and re-created on open (WT).

---

## 8. What changed since our 2026-10-08 notes (`docs/research/delta.md`)

- **Still true**: no per-hunk accept/reject, through 0.19.2 (§2.5).
- **Comments are richer than the notes said**:
  - pending "N comments" summary inside the draft;
  - replies from the summary;
  - comments-only messages editable via their heading (RN 0.19.0);
  - comments on deleted text detach from file views (RN 0.11.0);
  - tag-based agent reply linking (RN 0.9.0, 0.11.0, 0.19.0).
- **External Changes reports** (user, terminal or script edits surfaced to the agent and the transcript) are not in
  the old notes (D101 l.251; RN 0.19.0).
- **Since the notes**:
  - `Stay Open When Window Closed` was removed in 0.19.2 in favour of `delta daemon start` (RN 0.19.2).
  - The Inbox exists with `@`-mentions (RN 0.19.0).
- **Correction**: the old notes say the agent pushes to `local` to "update user's clean checkout in place". That is
  right, but it is git's push semantics, not a Delta merge: a dirty checkout makes the push fail (RS).

---

## Implications for pile

pile is a single-user, local, markdown-files app whose editor invariant is "the file is the document; bytes change
only through recorded transactions" (`docs/PLAN-editor.md` I1, I2), with agent writes already planned as
`Origin::Agent` transactions mapped through history (PLAN-editor D4, D6). Delta's design solves multi-user code review
on a CRDT. Below is what transfers, what to change, and what to skip.

### A. The threads view

1. **Make the thread a read-only document you can put a cursor in.** Build it from the same editor element as pages,
   with motions, selection, `Cmd+F` and `Cmd+A` expansion. Agent text can't be edited, so typing in it has a
   free meaning: comment (Z-INTRO; CM).
   - Only the trailing draft is editable.
   - Edit-and-resend of a past user message truncates the thread (TH). That is cheap and worth having.
2. **Persist threads as files pile owns**, e.g. `~/Pile/.pile/threads/<id>.md` or JSONL plus a markdown rendering.
   - Delta's 3-day purge and server copy exist only because of sync (TH §Archive). pile needn't purge anything.
   - Keep archive (hide, don't delete) and **Recent ranked by last prompted, not last opened** (TH; RN 0.12.0). That
     ranking detail is right for "find the thread I was working in".
3. **Titles**:
   - Auto-generate them, but prefer an initial `#` heading if the user wrote one (RN 0.17.0).
   - Fold delivered comments and the files touched into the title prompt (RN 0.17.0).
   - Rename with `F2`.
4. **Rail**:
   - one marker per user turn, with a muted summary;
   - comment counts per turn (RN 0.17.0, 0.19.0);
   - `Option`+scroll and `Cmd+[`/`]` stops.
   - It is the cheapest way to make long threads navigable. Turn bookmarks are optional.
5. **Tool activity**:
   - Collapsible summary rows ("Thought 1 time, ran 1 search", HOME).
   - Never collapse while the cursor is inside (RN 0.11.0).
   - Each file-edit row links to the page and its diff (`Option+Enter`, TH).
6. **Thread search tool for the agent** (PR; RN 0.6.0):
   - pile's threads are local files, so a `search_threads`/`read_thread` tool is trivial.
   - Thread links between threads and pages give the "find the conversation that produced this" property Delta only
     promises (Z-DB).
7. **Skip for v0**: subthreads, review threads, land threads, fork-by-agent and cross-thread agent messages. They
   exist to coordinate parallel worktrees and teams (TH; RS). One thread, one agent, optional subagents later.

### B. Where agent writes land, and the diff

8. **No per-thread copies of notes. Write through pile's editor into the real file, as `Origin::Agent` transactions
   tagged with the thread and turn id.**
   - This is pile's invariant, and it is what Delta's **Existing Local Checkout** mode does (DG §In place).
   - Delta's isolation exists because builds, ports and branches collide (B-WT). Notes have none of that, and a
     shadow copy would break "the file is the document".
   - The cost: no isolation between concurrent threads on the same page. Mitigate it with B.11 below, not with
     copies.
9. **The thread's diff = the transactions it recorded**, grouped by turn. Offer two bases:
   - **This turn**: Delta's Last Turn (RS; ST).
   - **Whole thread**: everything since the thread's first edit. Delta's branch base, with no git.
   - Because pile logs every transaction with its origin, both are exact and need no snapshot.
   - Show `+`/`−` markers as an option (ST §Appearance).
   - Prefer **word-level** highlights for prose. Delta shows no evidence of intra-line diff (§2.4), and line diffs
     are poor for paragraphs. [INFERENCE: a reflowed paragraph renders as one whole-line change in a line diff.]
10. **Per-file Seen**, cleared by new edits, with an `n/N` count (RS). It is small and very useful when a turn
    touched many pages.
11. **Go beyond Delta with per-hunk revert.** Delta has no hunk accept/reject (§2.5), and its only undo is
    revert-to-cursor for everything.
    - Since agent edits are already applied, the natural action is **Revert this hunk** (or this file, or this
      turn). Each is a new inverse transaction, logged and undoable, built by mapping the turn's inverted ChangeSet
      through later edits (PLAN-editor D6). Not "accept/reject" of a pending proposal.
    - Keep **Revert thread to here** as Delta's cursor-point revert (TH): an inverse of every agent transaction
      after that turn, mapped through the user's later edits.
    - **Never restore snapshots.** Restoring a snapshot would erase the user's interleaved typing. Delta's revert
      skips worktrees that "now use a different checkout" (TH), which is a hint that snapshot-style rewinds have
      edge cases.
12. **Conflict policy for a page open while the agent writes.**
    - Agent transactions are remote edits mapped into the user's history, so the user's undo never undoes the agent
      (PLAN-editor D6).
    - User edits made during a running turn should be reported to the agent between tool rounds as a compact
      "external changes" diff. This is Delta's External Changes report (D101 l.251; RN 0.6.0, 0.19.0).
    - If the agent's edit targets text that changed since it read it, fail the tool call with the current text
      instead of guessing. [INFERENCE; this is the CM6/Zed "path changed" class of error Delta had to fix, RN 0.17.0.]

### C. The comment-queue flow

13. **Typing over agent output or a diff makes a pending comment.**
    - In pages, typing edits by default. Make the comment mode an explicit toggle (`Cmd+Option+C` analogue) and the
      `Cmd+Option+M` command (CM).
    - In the **diff view**, default to comment mode, as Delta does (CM; RN 0.1.1).
    - With no selection, expand the anchor to the enclosing block: paragraph, list item, table cell (RN 0.9.0,
      0.18.0).
14. **Pending comments render as an "N comments" block at the top of the draft.** It is read-only but has a cursor
    (RN 0.6.0). Each item shows:
    - the file or turn;
    - the line;
    - a fading excerpt;
    - an editable body.

    Click jumps to the anchor; `Option+Enter` jumps back (CM).
15. **Sending**:
    - One `Cmd+Enter` sends the draft plus all comments, or the comments alone (CM).
    - `Cmd+Enter` inside a comment sends everything too. Don't add Delta's "deliver without returning to the
      composer" as a separate path: in single-user pile it is the same action.
16. **Serialisation (Delta's is undocumented, so define ours explicitly and test it).** Send one block per comment:
    `<comment id="c3" target="page:Projects/x.md" range="L12:4-L14:9">` + exact quoted text + body. Ask the agent to
    answer each in `<reply to="c3">…</reply>`.
    - Release notes show Delta does this kind of tag linking and suffered stray and partial closing tags while
      streaming (RN 0.9.0, 0.11.0, 0.19.0). Parse tags incrementally and hide incomplete ones.
    - Send the complete quoted text even for long selections (RN 0.6.0).
17. **Replies link both ways** (CM), and resolve is a click.
    - Delta has no resolve (§3.6). For a single user, a "done" state that folds the comment into a gutter mark is
      enough.
    - Delivered comments on pages collapse into gutter marks, with a show/hide toggle (`Cmd+Option+V`).
18. **Draft safety**:
    - `Escape` cancels a draft comment and undo restores it (RN 0.11.0).
    - Empty drafts vanish when the cursor leaves (RN 0.19.0).

### D. Anchoring that survives later edits

19. **Don't build DeltaDB's fragment identities.** They need a CRDT text (Zed `text::Anchor` = insertion Lamport
    timestamp + offset + bias, ZA; GPL). PLAN-editor already rejected Zed's CRDT for pile.
20. **Use pile's own change mapping instead.**
    - Store a comment anchor as `(file, from, to, assoc)` at a known log position.
    - Map it through every later transaction with `ChangeSet::map_pos` (CM6 RangeSet semantics; PLAN-editor D3).
    - Persist the mapped range plus the quoted text.
    - For edits pile didn't see (an external editor, a git pull), re-find the quote with a fuzzy match. [INFERENCE:
      the same approach as W3C Web Annotation TextQuoteSelector with prefix/suffix context.]
21. **Deleted anchors go "outdated", not re-attached.** If the mapped range collapses to empty because the text was
    deleted, mark the comment *outdated* and keep it in the thread, but stop drawing it on the page. This copies
    Delta's 0.11.0 behaviour (RN 0.11.0).

### E. Attribution

22. **Every logged transaction carries `origin = user | agent{thread, turn, skill}`.** pile's log already records
    ops (PLAN-editor "edit log already speaks changes").
    - That gives Delta's "each delta records who made the change" (DG) for free.
    - It also enables a page-level "who wrote this span" view: map spans forward through later ops. Delta only
      promises this view (Z-DB; RM "Graph view").
    - Show it as a quiet gutter tint per agent turn, with a jump to the turn.
23. **Edits detected from disk are attributed as `external`, never guessed.** Delta's caveat: "a display hint, not
    proof of who made the change" (D101 l.251).

### F. Background and triggered work

24. **Delta has no triggered or scheduled runs today** (§5). For pile's reminders and triggers:
    - Run the thread headless.
    - Write through the same transaction path.
    - Post an OS notification that previews the final response (RN 0.10.0).
    - Mark the thread unread.
25. **Add a small Inbox** for "a background run finished and changed pages X, Y" and "a run needs input".
    - Delta's Inbox is only for mentions and invites (D101 l.98). pile's version should list finished runs, each
      linking to the thread's This-turn diff with Seen state.
    - Don't notify while subagents are still working (RN 0.11.0).

### What to avoid

- **Isolation by copy** (worktrees or checkouts) for notes. It breaks "the file is the document" and adds a
  pull/push/land vocabulary pile doesn't need (RS; B-WT).
- **No undo below whole-turn revert.** Delta's only undo is "revert everything after the cursor" (TH §Revert). Ship
  hunk, file and turn reverts as inverse transactions.
- **No permission model.** Delta "does not ask before calling tools", including destructive ones
  (docs/research/delta.md §4, from agentic-safety.md). pile should keep approvals for anything outside `~/Pile`.
- **Server-dependent history.** Delta purges archived threads locally after three days and needs a connection to
  reopen them (TH).
- **Undocumented comment serialisation.** Delta's reply-linking bugs came from tag parsing (RN 0.9.0, 0.11.0,
  0.19.0). Write ours down and give it streaming tests.
- **Fixed keybindings.** Delta has no rebinding (KB). Keep pile's actions rebindable.
- **Multiplayer machinery** (attributed drafts, verdict badges, follow mode) and **change guides as a required
  step**. A guide is a nice `/explain-changes` skill for big turns, not a gate (RS).
