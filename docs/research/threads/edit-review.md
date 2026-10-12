# How tools let a person review agent edits — evidence for pile threads

Written 2026-10-12 for the threads design (thread view + diff of what the thread changed + a Delta-style comment
queue). Pages were fetched on 2026-10-12.

**Sources**
- Zed source: sparse clone at `~/ref/zed-agent` @ `fa1b94c6` (2026-10-12). It contains `crates/{action_log,agent_ui,agent,acp_thread,agent_settings}` and `docs/src/ai`.
- Zed full tree: `~/ref/zed` @ `f16f965` (keymaps, `language`).
- Codex: `~/ref/codex` @ `a9b0815`.
- CodeMirror: `~/ref/codemirror/{state@9c80127, commands@5b9bac9}`.

**Labels:** [INFERENCE] marks my own reading; it is not stated by the source. "snippet" means only search-result text was seen, not the page.

**Licences that matter if pile borrows**
- **Zed:** `action_log` and `agent_ui` are **GPL-3.0-or-later** (`crates/action_log/Cargo.toml:6`, `crates/agent_ui/Cargo.toml:6`). Take ideas only, no code.
- **OpenAI Codex:** **Apache-2.0** (`~/ref/codex/LICENSE`).
- **VS Code and the Copilot Chat extension:** **MIT** (GitHub API `spdx_id` for `microsoft/vscode` and `microsoft/vscode-copilot-chat`).
- **CodeMirror 6:** **MIT**. pile already ports it (PLAN-editor D3/D6).
- **Cursor, Claude Code, Delta, Google Docs, Word, Notion:** closed. Designs only.

---

## 0. Findings in one screen

1. **Almost every coding tool writes agent edits to disk first and reviews them afterwards.** "Pending" means *unreviewed*, not *unwritten*. This holds for Zed, Cursor, VS Code (legacy harness), Claude Code in acceptEdits/auto mode, and the Codex app. The exception is Claude Code's Manual mode in VS Code, which shows a proposal diff *before* writing (§4).
2. **Prose tools do the opposite: AI edits are proposals until accepted.**
   - Google Gemini "Suggest edits" uses the suggestion system and stays private until approved.
   - Notion AI offers accept / discard / try again.
   - Copilot in Word offers Replace / Insert below / Regenerate (§7).
3. **The review unit everywhere is the line hunk, with Keep/Reject per hunk, per file and for all.**
   - Zed: Keep, Reject, Keep All, Reject All, with `cmd-y`, `cmd-alt-z`, `shift-alt-y`, `shift-alt-z`.
   - VS Code: Keep/Undo.
   - Codex app: stage/revert by hunk.
   - None of these review prose at word level. Zed's word diff switches off above 8 lines or 512 bytes per hunk, so a long markdown paragraph gets no word diff (§1.8).
4. **User edits that land during an agent turn are where the tools lose data.**
   - Zed's ActionLog folds *non-overlapping* user edits into its diff base. User typing *inside* an agent hunk stays in that hunk, so Reject reverts it too. Zed's own comment says "Not sure how to disentangle edits made by the user from edits made by the AI" (`action_log.rs:785-791`).
   - Cursor staff say protecting manual edits is "a guideline, not a hard rule" for the model.
   - VS Code has a series of issues where Keep/Undo replays stale diffs over user work (§3, §8).
5. **Revert by turn is a whole-tree snapshot almost everywhere**, and the snapshot overwrites user edits made after it:
   - Zed: git checkpoint.
   - Cursor and VS Code: checkpoints.
   - Claude Code: `/rewind`, which does not track changes made through Bash, subagents or external edits.
   - Codex: removed its `/undo` (ghost snapshots are compatibility-only).
   - No tool does *selective* undo of one turn mapped through later edits.
6. **Batch-then-send comments are converging:**
   - GitHub "Start a review" with pending comments, then Submit. Copilot acts on the whole submitted review.
   - Copilot "Add to batch" and "Fix batch with Copilot".
   - VS Code Agents window: "Add Feedback" ×N, then "Submit Feedback". It also works on Markdown, and resolved comments disappear.
   - Codex app: inline comments plus an explicit follow-up message.
   - Delta: start typing on a selection to create a comment; comments go with the next send.
7. **Anchoring.**
   - GitHub stores dual coordinates (`line` + `original_line`, `commit_id` + `original_commit_id`, `side`). A comment goes "outdated" rather than disappearing.
   - Google Docs keeps orphaned comments, labelled "Original content deleted".
   - Word **deletes** a comment when its anchor text is deleted, unless Track Changes is on. Users hate this.
   - Rewriting a whole paragraph destroys anchors (Copilot in Word, Docs sync tools).
8. **External ACP agents bypass the editor in practice.**
   - Zed reviews only its own agent's edits. ACP's `fs/write_text_file` route "had several issues", saw "very little adoption", and was "removed" in ACP v2 (Zed maintainer, discussion #56048).
   - So Claude Code or Codex over ACP will write to disk with their own tools. pile cannot rely on them calling back into its editor.

---

## 1. Zed agent panel (docs + source, GPL: ideas only)

### 1.1 Where edits land
- Zed's own agent edits the **live buffer** in one transaction tagged as agent-authored, then records it in the ActionLog:
  - `buffer.start_transaction(); buffer.edit(edits…); buffer.end_transaction_with_source(BufferEditSource::Agent, cx)`, then `action_log.buffer_edited(...)` (`crates/agent/src/tools/edit_session.rs:1020-1027`).
- ACP `write_text_file` (for external agents that used it) takes the agent's **whole-file content** and diffs it against the current snapshot (`text_diff`). It applies the minimal edits as one `BufferEditSource::Agent` transaction, runs format-on-save, calls `buffer_edited` again, and **saves to disk** (`crates/acp_thread/src/acp_thread.rs:7088-7180`).
  - This is the shape pile wants: whole-file in, minimal ChangeSet out, through the editor.
- Edits are on disk immediately. Review is a separate "unreviewed" layer (docs: "Once the agent has made changes… the panel will surface which files, how many…", `docs/src/ai/agent-panel.md:123-129`).
- **External agents over ACP: there is no review.** A user asked for accept/reject for external agents: "edits are final" (https://github.com/zed-industries/zed/discussions/56048). A maintainer replied:
  - the feature "relied on some ACP filesystem apis that had several issues";
  - there was "very little adoption of these apis from agent teams";
  - "for ACP v2 we've actually removed these apis".
  - A later user: "it doesn't even list the changes done by external agents like Claude Code".

### 1.2 The ActionLog model: one diff base per buffer per thread
- `ActionLog { tracked_buffers: BTreeMap<Buffer, TrackedBuffer>, linked_action_log, last_reject_undo, file_read_times }` (`action_log.rs:52-65`).
- `TrackedBuffer { diff_base: Rope, unreviewed_edits: Patch<u32>, status: Created{existing_file_content}|Modified|Deleted, version, diff: BufferDiff, snapshot }` (`action_log.rs:1263-1281`).
  - The "agent diff" is `diff(diff_base, buffer)`.
  - `diff_base` starts as the file at first read. It is moved forward by Keep and by user edits.
- **The log is not split by turn.** There is one cumulative unreviewed set per thread (no turn field in `TrackedBuffer`).
  - Subagents get their own log, linked to the parent's, "to track individual diffs for this subagent, but also… associate the reads/writes with a parent review experience" (`action_log.rs:57-60`).
- Every buffer change is sent to a background task tagged `ChangeAuthor::User | Agent`.
  - Agent edits come in through `buffer_edited` → `schedule_diff_update(ChangeAuthor::Agent)` (`:599-606`).
  - Any other buffer edit counts as **User** (`handle_buffer_edited` → `ChangeAuthor::User`, `:240-245`).

### 1.3 How user edits during or after a turn are treated
- `track_edits`: when the author is `User`, `apply_non_conflicting_edits(unreviewed_edits, user_edits, &mut base_text, new_text)` copies each user edit **into the diff base**, unless it overlaps an unreviewed agent hunk (`action_log.rs:349-356`, `:1141-1205`).
  - Effect: user typing *outside* agent hunks never shows up as an agent change.
  - User typing *inside* an agent hunk is a "conflict" and is left in the hunk.
  - The test `test_overlapping_user_edits` shows both cases (`:1504-1598`): a user `Z` typed inside the agent's modified rows stays part of the same hunk with `old_text "def\nghi\n"`.
  - [INFERENCE] Rejecting that hunk restores `def\nghi` and throws away the user's `Z`.
- Files the agent created and the user then edited cannot be rejected cleanly. The code keeps both: "Not sure how to disentangle edits made by the user from edits made by the AI… preserve both to avoid data loss. TODO: … disable 'Reject' after user makes some edit" (`:784-791`).
- Git commits count as acceptance. `keep_committed_edits` watches the git diff base, and when a commit contains exactly an unreviewed agent hunk, "assume the user wants to keep it" (`:377-469`).
  - A race in this was fixed later ("Sometimes the action log would not auto-accept agent edits when commiting", PR #53884 in the commit log at https://forge.steck.dev/mirrors/zed/commits/tag/v1.0.0/crates/action_log).
- **Stale reads.** The log records each file's mtime at read (`file_read_times`, `:63-64`, `:88-102`). Before an edit:
  - If the buffer is **dirty**, Zed prompts the user: Save / Discard / Keep. "Keep" cancels the agent's write and tells the model to "Ask the user how they'd like to proceed" (`edit_session.rs:1047-1048`, `:1068-1156`).
  - If the mtime changed since the agent read the file, a failed `old_text` match tells the model "The file has changed on disk since you last read it… Please read the file again" (`edit_session.rs:1051-1055`, `:970-982`).
  - Edits match old text (fuzzy matching is allowed); they do not use offsets.

### 1.4 Keep / Reject and their granularity
- `keep_edits_in_range(buffer, range)` takes every unreviewed edit whose rows intersect the range, copies the agent's text into `diff_base`, and drops the edit from the unreviewed set (`:641-710`).
- `reject_edits_in_ranges(buffer, ranges)` writes the `diff_base` text back over each intersecting hunk with a normal `buffer.edit`, then **saves** (`:712-894`).
  - Created files are deleted only if their content is still exactly the agent's (`:757-783`).
  - Deleted files are restored from `diff_base` (`:800-814`).
- `keep_all_edits` sets `diff_base = snapshot` for every buffer (`:896-922`). `reject_all_edits` rejects every buffer and stores a single `LastRejectUndo` (`:924-966`).
- **Reject can itself be undone**, from a toast: `undo_last_reject` re-applies the captured agent text by anchor ranges, "best-effort… if buffers have been closed or modified externally, those buffers will be skipped" (`:976-1023`; toast `agent_diff.rs:418-441`).
  - Only the *last* reject can be undone. Undo for created files is "NOT currently supported" (`:33-41`).
- Granularity is the **line hunk**. Edits are converted to row ranges (`point_to_row_edit`, `:1231-1254`), and Keep and Reject intersect rows.

### 1.5 Review surfaces
- The **"Review Changes"** multibuffer tab (`agent::OpenAgentDiff`) shows "all changes" from all files in one scrolling editor. Each hunk has **Reject** and **Keep** buttons; a toolbar has **Reject All** and **Keep All** (`agent_diff.rs:787-850`, `:1143-1167`).
  - Docs: "accept or reject each individual change hunk, or the whole set" (`agent-panel.md:127-129`).
- **Inline single-file review** (`agent.single_file_review: true`): the same keep/reject controls appear in the normal editor. This "temporarily overrides the buffer's git diff while review is active" (`agent-panel.md:131-132`). Entering review "jump[s] to first hunk" (`agent_diff.rs:1633`).
- Summary bar above the composer: files and lines changed (`diff_stats`, `action_log.rs:1036-1039`).
- macOS keys (`~/ref/zed/assets/keymaps/default-macos.json:235-239`):
  - Keep: `cmd-y` / `cmd-alt-y`
  - Reject: `cmd-alt-z`
  - KeepAll: `shift-alt-y`
  - RejectAll: `shift-alt-z`
- **Comments on the diff: none.** Feedback goes through the composer. Multi-line selections pasted into it become @-mentions with file context (`agent-panel.md:145`).

### 1.6 Checkpoints and rewind
- Before each user message, Zed takes a **git checkpoint of the whole worktree** (`git_store.checkpoint`, `acp_thread.rs:6374-6383`). "Restore Checkpoint" sits at the top of the message (`agent-panel.md:72-76`).
- `restore_checkpoint` cancels the turn, truncates the thread, calls `reject_all_edits`, then `git.restore_checkpoint` (`acp_thread.rs:6777-6809`).
  - [INFERENCE] Restoring the whole tree also reverts user edits made since that message.
- Editing an earlier prompt first **keeps all earlier edits** ("we keep/accept them since we're not regenerating the prompt that created them"), then rewinds (`thread_view.rs:2378-2412`).
  - So Zed has no per-turn unreviewed state. It approximates per-turn by auto-accepting earlier turns.
- Checkpoints depend on the agent: "Restoring threads from history, checkpoints… depend on the agent integration" (`agent-panel.md:29`).

### 1.7 Persistence and finding threads
- Thread History holds "all your threads across all projects, sorted chronologically". Archive is in the sidebar (`agent-panel.md:52`).
- A sidebar groups threads by project and shows status and agent (`parallel-agents.md:16`).
- **Worktree isolation**: "If two threads might edit the same files, start one in a new Git worktree". Archiving a thread "saves the worktree's Git state and removes it from disk", and restoring it "restores the worktree" (`parallel-agents.md:84-92`).
- Pending review state is in-memory per thread. One report says switching models cleared the pending review (https://github.com/zed-industries/zed/issues/44060; closed as not reproducible).

### 1.8 Word-level diff limits (relevant to prose)
- `word_diff_enabled` (default true) highlights changed words "within modified lines" (`~/ref/zed/crates/language/src/language_settings.rs:178-183`).
- It is skipped for hunks over `MAX_WORD_DIFF_LEN = 512` bytes or `MAX_WORD_DIFF_LINE_COUNT = 8` lines (`~/ref/zed/crates/language/src/text_diff.rs:6-7`, `:322-333`).
- [INFERENCE] A markdown paragraph written as one line longer than 512 bytes, with one word changed, renders as a whole-line delete and insert.

---

## 2. Cursor (closed)

- **Where edits land: on disk, as the agent works.** "Agent's edits are applied as it works. Review them in the diff view and reject anything you don't want" (https://cursor.com/help/ai-features/agent.md). "The diff view shows changes as they happen… click Stop… to cancel and redirect" (https://cursor.com/learn/reviewing-testing).
- **Review unit and controls**, at three levels: inline per-hunk accept/reject, per-file in the **Review** pane ("accept or reject changes for the current file and move to the next file", https://forum.cursor.com/t/how-to-navigate-to-the-changes-made-in-chat-to-accept-or-reject-them/145639), and per-session **Keep All / Undo All** (staff, https://forum.cursor.com/t/updating-cursor-during-agent-review-wiped-hundreds-of-files/168872).
  - 2.0 added a multi-file review: "view all changes from Agent across multiple files without needing to jump between individual files" (https://cursor.com/changelog/2-0).
  - 2.4 fixed keep/undo-all buttons not showing, "stale diff views from previous sessions remaining visible after app restart", and the diff UI not appearing for dotfiles (https://cursor.com/changelog/page/12).
  - Pushback on the consolidated diff: "when I accept a change now, the changes and file disappear from the diff view"; "I much preferred the previous 'Next File' system"; users want full-file context (https://forum.cursor.com/t/i-dont-like-the-new-cursor-diff-view/145154).
  - Cursor 3's Agents Window adds a "New diffs view" and worktrees per agent (https://cursor.com/docs/agent/agents-window.md, https://cursor.com/changelog/3-0).
- **Auto-accept and trust.** A setting "Should Auto Accept Diffs" exists. A regression "silently auto accepted" edits before review; a user said "The primary reason I use Cursor is to review and explicitly accept every change… Implicit acceptance… severely undermines trust" (https://forum.cursor.com/t/cursor-keeps-auto-accepting-its-own-changes/152233).
  - Another regression in Feb 2026 applied changes with no Keep/Undo at all (https://forum.cursor.com/t/agent-mode-no-longer-shows-review-accept-interface-and-applies-file-changes-automatically-after-recent-update/152581).
- **Checkpoints.** "Agent automatically creates them before making significant changes, capturing the state of all modified files… Restoring a checkpoint reverts files only; it does not remove messages". "Checkpoints are stored locally and separate from Git" (https://cursor.com/docs/agent/overview.md). To shorten the conversation, "fork the chat from an earlier message" (https://cursor.com/help/ai-features/agent.md).
- **User edits between turns.** Staff:
  - "Between turns, the agent gets a diff of your manual edits and the prompt includes an instruction like 'if the user reverted it, leave it as is', but at the model level it's still a guideline, not a hard rule, so sometimes edits get overwritten" (https://forum.cursor.com/t/agent-reverts-my-manual-edits-in-between-queries/158451).
  - "The Agent in later turns can overwrite manual edits, even if the new request is not related", with a suggested workaround of git commit or stash (https://forum.cursor.com/t/editor-can-lose-overwrite-code-during-iterative-edits/159450).
- **Persisted review state, and data loss.**
  - About 380 files were pending. After Keep and an app update, "the actual file contents were gone (or reduced to stubs)". Staff: "pending Agent review state being restored during startup" (forum 168872, above).
  - Stale pending diffs reappear after reopening, compared "to outdated versions" (https://forum.cursor.com/t/reopening-cursor-requires-re-approval-of-past-agent-changes-diffs/155566).
- **Comments.**
  - Agent Review ("Find Issues") flags problems line by line (https://cursor.com/learn/reviewing-testing). It runs automatically after commits or via `/agent-review` (https://cursor.com/docs/agent/agent-review.md).
  - **Bugbot** comments on PRs with "Fix in Cursor" and "Fix in Web", reads top-level and inline PR comments as context, and Autofix pushes to a new branch, at most 3 attempts per PR (https://cursor.com/docs/bugbot.md).
  - Queued follow-up messages are "delivered at the agent's next tool call" (https://cursor.com/docs/agent/overview.md).
  - I found **no** documented feature for batching comments on local diffs.

## 3. VS Code Copilot edits / agent mode (MIT client)

Main page: https://code.visualstudio.com/docs/agents/run/review-code-edits

- **Where edits land: two harnesses.**
  - Local / legacy: "After the agent edits and saves a file, VS Code marks the edits as pending… It doesn't mean that the edit is waiting to be written to disk." Pending state "is restored when you reopen VS Code". Files show a squared-dot badge.
  - **Agent Host** (new): "applies and saves edits directly in the session's folder or isolated Git worktree. These edits don't have a pending review state". Its Changes view "doesn't provide the same per-edit Keep and Undo workflow".
  - Sensitive paths are gated before the write: `chat.tools.edits.autoApprove` (glob→bool) "show[s] a diff and ask[s] you to approve or reject the edit before it is applied".
  - The doc warns that edits made through the terminal or MCP may not be tracked.
  - History: Copilot Edits (Nov 2024) had a "Working Set" and "will not make changes outside of the Working Set" (https://code.visualstudio.com/blogs/2024/11/12/introducing-copilot-edits).
- **Review controls.** An editor overlay steps through edits, each with **Keep** / **Undo**, or hover a change to accept or reject it. The chat view accepts or rejects all. Resolving one file opens the next (`chat.editing.revealNextChangeOnResolve`).
  - **Git as review:** "If you stage your changes… pending edits are automatically accepted. If you discard your changes, any pending edits are also discarded."
  - `chat.editing.autoAcceptDelay` auto-keeps after a countdown; hovering pauses it.
  - `chat.checkpoints.showFileChanges` adds per-request file and ± summaries with "View All File Changes".
  - Key-collision complaint: Ctrl+Backspace for "Undo Chat Edits" "suddenly… means 'revert everything, with no way to get back'" (https://github.com/microsoft/vscode/issues/248041).
- **Checkpoints.** `chat.checkpoints.enabled`: "Before processing each request, VS Code creates a snapshot of affected workspace files."
  - Restore "removes subsequent requests… and restores the workspace files"; **Redo** brings them back.
  - Editing a prior prompt (`chat.editRequests`) "reverts file changes made by that request and all subsequent requests, then resends". "Fork Conversation" branches from a checkpoint.
  - "doesn't reverse completed terminal commands… Checkpoints are temporary and don't replace Git."
- **Batched comments: the Agents window.** "Select a range of code in a changed file, select **Add Feedback**, and enter a comment… Add more comments on other selections or files, and then select **Submit Feedback** to send them to the agent. The agent reads your comments, makes the requested edits, and resolves each comment. Resolved comments disappear from the diff view."
  - "**Markdown files follow the same feedback flow**… use **Locked** mode in the Markdown editor to add range-based feedback. Feedback stays in sync if you reopen the file in the text editor."
  - Per-file "**Mark as Reviewed**… clears if you or the agent changes the file again".
  - "Add PR Comment" (`chat.experimental.agentsWindowPRComments`) posts to GitHub "and doesn't send it to the agent". Feedback to the agent and comments on the PR are kept separate.
  - Final actions: Commit / Merge / Checkout / Discard.
- **Interleaving bugs** (docs say nothing about user edits made during a pending session):
  - #265794: Keep applies "a composite of all intermediate diffs… older, superseded revisions… reapplied, overwriting subsequent manual fixes" (https://github.com/microsoft/vscode/issues/265794).
  - #307439: a reopened session shows a stale pending overlay "even if I manually edited those files"; Keep/Undo don't respond (https://github.com/microsoft/vscode/issues/307439).
  - #340829 (Oct 2026): a stale session's edits "overwrote newer contents… across multiple files" (https://github.com/microsoft/vscode/issues/340829).
  - #295666: no session attribution for pending edits, which is confusing when edits come from Copilot CLI or Codex (https://github.com/microsoft/vscode/issues/295666).
  - Community #183864: "Keep & Continue" re-applies stale diffs; "Undo & Continue" reverts everything "with no warning" (https://github.com/orgs/community/discussions/183864).

## 4. Claude Code (closed) and OpenAI Codex (Apache-2.0)

### 4.1 Claude Code
- **Permission modes:** `default`/Manual, `acceptEdits`, `plan`, `auto`, `dontAsk`, `bypassPermissions`. Since v2.1.283 **auto** is the starting mode: a classifier reviews actions instead of the user (https://code.claude.com/docs/en/permission-modes).
  - Docs endorse post-hoc review: "Use `acceptEdits` when you want to review changes in your editor or via `git diff` after the fact".
  - acceptEdits also auto-approves `rm`, `mv`, `cp` and `sed` in the working directory (same page). Those changes escape checkpoints (below).
  - Cloud sessions "pre-approve file edits regardless of mode".
- **IDE diff = a proposal before the write.**
  - VS Code Manual mode "shows a side-by-side comparison of the original and proposed changes, then asks for permission. You can accept, reject, or tell Claude what to do instead."
  - The user can edit the proposal; "Claude is told that you modified it".
  - Per-change **Accept this change / Reject this change** (v2.1.275+). Proposals with more than 100 changes are whole-file only (https://code.claude.com/docs/en/vs-code).
  - JetBrains uses the IDE's native diff viewer via a local `ide` MCP server (https://code.claude.com/docs/en/jetbrains).
  - **Plan mode in VS Code** "opens the plan as a full Markdown document where you can add inline comments to give feedback before Claude begins". This is comments on a markdown document used as agent input.
- **Checkpointing / `/rewind`** (https://code.claude.com/docs/en/checkpointing):
  - It "captures the state of your code before each prompt"; 100 checkpoints per session; they persist with the conversation.
  - Menu: **Restore code and conversation / Restore conversation / Restore code / Summarize from here**.
  - Limits: "does not track files modified by Bash commands"; subagent edits ("Use git to revert them"); "Manual changes you make to files outside of Claude Code… are normally not captured"; mid-turn queued messages get no checkpoint.
  - The VS Code extension keeps "each file's first snapshot… as the baseline for its session diffs".
- **Files changed since read.** Edit is exact `old_string`→`new_string`. A file changed after the last read "can still be edited when `old_string` matches the current content exactly and unambiguously… the result notes that the file carries other changes" (https://code.claude.com/docs/en/tools-reference).
  - The older error was "File has been modified since read, either by the user or by a linter" (quoted at https://www.reddit.com/r/ClaudeAI/comments/1l7ilhu/claude_code_error_file_has_been_modified_since).
- **Issues:**
  - stale-write detection "logs telemetry but does not prevent overwrite" (#27941);
  - Restore code missing or partial (#14002);
  - rewind offers to undo deletions it can't restore (#34368);
  - auto mode steers the model to edit via Bash, "which silently disables checkpointing" (#94657);
  - checkpoints cannot be restored (#15403);
  - feature request to expose rewind headlessly for editors (#16976).
  - All at https://github.com/anthropics/claude-code/issues/<n>.

### 4.2 OpenAI Codex
- **Where edits land.**
  - Locally: the working tree inside a sandbox (`read-only` / `workspace-write` / `danger-full-access`; approvals `on-request` / `never`; `approvals_reviewer = user | auto_review`) (https://learn.chatgpt.com/docs/sandboxing).
  - Cloud: "Each task has its own workspace"; then "commit or open a pull request" (https://learn.chatgpt.com/docs/cloud).
  - `codex apply` runs `git apply` on the cloud diff and "exits non-zero if `git apply` fails (for example, due to conflicts)" (https://learn.chatgpt.com/docs/developer-commands?surface=cli).
  - The app has `/worktree` and `/fork` (https://learn.chatgpt.com/docs/reference/slash-commands).
- **Review pane** (https://learn.chatgpt.com/docs/code-review?surface=app). "reflects the state of your Git repository, not just what Codex edited. It includes… changes you made yourself".
  - Scopes: **Unstaged / Staged / Commit / Branch / Last turn**.
  - Stage, unstage or revert per diff, file or **hunk**: "Use staging when you want to accept part of the work, and revert when you want to discard it."
- **Comments on diff lines** (same page): hover a line → **+** → comment. "Codex treats inline comments as review guidance. After leaving comments, send a follow-up message that makes your intent explicit, for example, 'Address the inline comments…'."
  - So comments queue, and the user's next message carries them.
  - `/review` reports findings as inline comments "without changing your working tree", optionally in a detached chat.
- **Undo.**
  - The current CLI has no `/undo` (same CLI page).
  - Legacy `ghost_snapshot` config is "Compatibility-only" (`~/ref/codex/codex-rs/core/src/config/mod.rs:231-240`).
  - Issues: "bring back Undo / Redo for Codex-applied file changes" (#16784); "Clicking 'Undo'… should absolutely not be staging changes into git" (#5082); Undo "No changes reverted" (#28506); "Undo does nothing" (#10503).
  - All at https://github.com/openai/codex/issues/<n>.

## 5. GitHub pull-request review (the canonical batch model) and Copilot

- **Pending review.** After a line comment, **Start a review**: "your line comments are *pending* and only visible to you. You can edit pending comments anytime before you submit"; **Discard review** drops them all (https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/reviewing-proposed-changes-in-a-pull-request).
  - Single comments are still possible ("If you only want to add this one comment, click Comment"). "Batching your comments avoids sending multiple notifications" (https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/commenting-on-a-pull-request).
- **Selections.** Click a line number and shift-click (or drag) for multi-line comments. A file-level comment icon sits in the file header (same page).
- **Suggestions.** A ```` ```suggestion ```` block replaces the selected lines. The author clicks **Commit suggestion** or **Add suggestion to batch** → **Commit suggestions** as "a single commit", and suggesters become co-authors (https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/incorporating-feedback-in-your-pull-request).
- **Submit.** **Review changes** → summary → **Comment / Approve / Request changes** → **Submit review**.
- **Viewed.** "If the file changes after you view the file, it will be unmarked as viewed", and a progress bar counts viewed files.
- **Resolve and outdated.** **Resolve conversation** collapses a thread, and the Conversations menu lists "unresolved, resolved, and outdated" (commenting page).
- **Anchoring** (REST review-comment object, https://docs.github.com/en/rest/pulls/comments):
  - `path`, `commit_id` + `original_commit_id`, `line` + `original_line`, `start_line` + `original_start_line`, `side`/`start_side` ∈ LEFT|RIGHT ("LEFT for deletions… RIGHT for additions… or unchanged lines"), `subject_type` ∈ line|file, `in_reply_to_id`.
  - The legacy diff-relative `position` "is closing down".
  - "Not using the latest commit SHA may render your comment outdated if a subsequent commit modifies the line."
  - So each comment keeps its original coordinates forever, and the current coordinates are carried forward only while the line is untouched.
- **Copilot code review.** It leaves suggested changes, which can be applied singly or "a group of suggestions together in a single commit". It posts Comment reviews by default and "may repeat the same comments again, even if they have been dismissed" (https://docs.github.com/en/copilot/how-tos/use-copilot-agents/request-a-code-review/use-code-review).
- **Copilot coding agent and batched reviews.**
  - "batching your comments prevents Copilot from starting to work on individual comments before you have completed your review" (commenting page).
  - "submit all of your comments at once, triggering Copilot to work on your entire review" (https://docs.github.com/en/copilot/tutorials/cloud-agent/get-the-best-results).
  - Since Aug 2025 Copilot acts only when "explicitly mentioned with `@copilot`", so notes are not taken as commands (https://github.blog/changelog/2025-08-05-copilot-coding-agent-improved-pull-request-review-experience/).
  - **Fix with Copilot / Add to batch / Manage batch** (https://docs.github.com/en/copilot/how-tos/use-copilot-agents/cloud-agent/use-cloud-agent-on-github), and **Fix batch with Copilot**, where you "select which comments should be applied" (https://github.blog/changelog/2026-05-19-easily-apply-copilot-code-review-feedback-with-copilot-cloud-agent/).
  - Acknowledgement is an 👀 reaction plus a "Copilot started work" timeline event.

## 6. Delta (from pile's own research; DeltaThreads covers it in depth)
- The agent edits an **isolated per-thread clone**, not the user's folder (`docs/research/delta-local.md` §3).
- Changes tab with diff bases **branch / Last Commit / Last Turn** and a per-file **Seen** mark that resets on new edits. Documented: **no per-hunk accept/reject** (`docs/research/delta.md:32`, :82).
- Comments: "Select text in transcript, file or diff and just start typing → draft comment anchored to span". They stay pending until the next send, and agent replies link back (`delta.md:33`).
- Review threads with a change guide and **Submit Review** → Approve / Request Changes; **Pull Changes** (`delta.md:34`).
- "Revert Conversation to Cursor" restores conversation and worktrees together (`delta.md:37`).

## 7. Prose tools: Google Docs, Word, Notion, research prototypes

### 7.1 Google Docs suggesting mode
- Suggestions are deferred edits: "suggest changes… without changing the original text". "You'll see your change in a new color. Anything you delete will be crossed out" (https://support.google.com/docs/answer/6033474).
  - Each suggestion is a **card in the margin** that can be replied to like a comment, with **Accept / Reject** per card.
  - **Review suggested edits** offers a preview "with or without the changes" and **Accept all / Reject all**. Word tracked changes and Docs suggestions convert both ways.
- **Gemini "Suggest edits"** (Beta): **Accept suggestion / Reject suggestion** per suggestion, Good/Bad feedback, and Undo if resolved by mistake (https://support.google.com/docs/answer/16558954).
  - In 2026: edits "remain private until you approve them" (snippet, https://9to5google.com/2026/03/10/google-docs-gemini-upgrade/).
  - Gemini can also turn reviewer comments into suggestions (snippet, https://workspaceupdates.googleblog.com/2026/07/streamline-collaboration-in-google-docs-with-Gemini-powered-comment-workflows.html).
- **Anchoring.** Comments anchor to internal `kix.*` IDs. Comments that lose their anchor stay in the panel under **"Original content deleted"**, and can still be replied to and resolved (https://github.com/googleworkspace/cli/issues/169).
  - Tools that delete and reinsert a paragraph lose the comments anchored to it (snippet, https://github.com/tstapler/docspan/issues/92).
- **Criticism** (Ink & Switch, https://www.inkandswitch.com/upwelling/):
  - Docs treats "every consecutive sequence of character insertions or deletions as a separate suggestion… the document's margin quickly becomes cluttered".
  - After acceptance "an edit becomes indistinguishable from other text".

### 7.2 Microsoft Word track changes
- "Deletions are marked with a strikethrough, and additions… with an underline. Different authors' changes… different colors" (https://support.microsoft.com/en-us/word/training/track-changes-in-word).
  - Views: **Simple Markup** (a red margin line), **All Markup**, **No Markup**, **Original**. Balloons or inline. Filters by type and by reviewer.
  - Each change has a card with author and Accept/Reject; "Hover over the Accept or Reject button to see a preview".
  - Bulk actions: **Accept and Move to Next**, **Accept All Changes Shown** (respects filters), **Accept All**.
  - Tracking can be "For Everyone" or "Just Mine", and can be locked.
- **Comments die with their anchor.** "As long as the text that is the anchor of a comment is deleted, that action deletes the comment automatically". The workaround is to turn on Track Changes; users copy the document to keep comments (https://learn.microsoft.com/en-us/answers/questions/5298432/how-to-stop-comments-being-deleted-when-anchored-t).
- **Copilot in Word**: select → rewrite → **Replace / Insert below / Regenerate** (https://support.microsoft.com/en-us/word/copilot/edit-rewrite-content).
  - Secondary source, an AI-written Q&A answer summarising MS limitations: edits are tracked only if Track Changes is already on, and Copilot "may remove comments if it changes the paragraph they are anchored to" (https://learn.microsoft.com/en-us/answers/questions/5879482/word-and-copilot).

### 7.3 Notion
- Inline AI: "accept, discard, or ask it to try again" (https://www.notion.com/help/guides/notion-ai-for-docs, https://www.notion.com/help/notion-ai-faqs). How the proposal is rendered is not documented.
- Human **Suggested edits**: a "Suggesting" banner, suggestions "appear in the side of the page", ✔️/❌ per suggestion, reply to discuss. It covers text, heading and list blocks only, with no accept-all documented (https://www.notion.com/help/suggested-edits).
- Agents: "Every agent run is logged, and all changes are reversible" (snippet, https://www.notion.com/lp/pmcustomagents). Plan approval comes before runs. Revert is page-level version history.

### 7.4 Research prototypes for prose review (Ink & Switch)
- **Upwelling** (https://www.inkandswitch.com/upwelling/):
  - Edits live in named **drafts** (layers titled by intent, e.g. "Copyedit Section 2"), reviewed and merged as a batch. Every edit is always tracked.
  - Insertions get a light background. Deletions show as a ➰ mark you hover to reveal, "we avoid rendering deleted text in a strikethrough font".
  - "current word processors do not have a way of attaching comments to a particular text passage within such a comparison view".
  - A dyslexic writer: "I hate Track Changes!… I have to accept all of them and read it."
  - Reverting a merged draft should create an inverse draft rather than rewrite history.
- **Patchwork notebook** (https://www.inkandswitch.com/patchwork/notebook/2024-version-control/04/):
  - Prose diffs are "very noisy"; a margin "before → after" works for replacements.
  - "character count isn't the right metric for prose, but word/sentence counts are better".
  - Favourites: hover-to-show-deleted plus a minibar.
  - History grouped "by author and edit time" covers most cases (/03/).

---

## 8. Complaints, grouped

**Agent edits clobbering user edits**
- Cursor: protection is "a guideline, not a hard rule" (forum 158451, 159450, https://forum.cursor.com/t/need-guidance-on-how-to-handle-manual-changes-to-files/92234).
- VS Code: stale composite diffs re-applied over manual fixes (#265794, #340829, community #183864).
- Claude Code: stale-write detection that doesn't block (#27941).
- Zed: Reject reverts user typing inside an agent hunk (`action_log.rs:1504-1598` + `:815-888`, [INFERENCE] on the consequence), and created files edited by the user cannot be rejected (`:784-791`).

**Lost changes from persisted review state**
- Cursor: about 380 files wiped after a restart with pending review (168872); stale diffs reappear (155566).
- VS Code: stale overlay after reopening (#307439); kept changes lost after an update (https://github.com/microsoft/vscode/issues/262911).
- Zed: pending review cleared on a model switch (#44060).

**Undo that doesn't**
- Codex: #16784, #28506, #10503, #5082 (Undo staging into git).
- Claude Code: #14002, #34368, #15403; Bash edits bypass checkpoints (#94657).
- VS Code: Ctrl+Backspace reverts everything (#248041); "0 of 0 edits to keep or undo" (https://github.com/microsoft/vscode-copilot-release/issues/7217).

**Review fatigue and accept-all**
- Users and staff lean on Keep All / auto-accept (VS Code `autoAcceptDelay`; Cursor "Should Auto Accept Diffs").
- Docs margin clutter and the accept-all-to-read habit (Upwelling).
- Copilot repeats dismissed comments (Copilot review docs).
- Large consolidated diffs push users to want "Next File" and full context (Cursor 145154).

**Diff noise in prose**
- Git compares prose "line-based" (Upwelling).
- SemBr: one sentence per line so that "a change to one sentence… shows up as a change to one line, rather than as a reflow of the entire paragraph", plus "pass the --word-diff option" (https://github.com/sembr/specification).
- The opposite convention, one line per paragraph, is pushed by markdown-prose-hooks (snippet, https://pypi.org/project/markdown-prose-hooks/0.5.1/). The community is split.
- prosediff exists "for prose, where a line is a whole paragraph, a change is a few words inside it, paragraphs move" (snippet, https://github.com/raffaelemancuso/prosediff).
- Zed's word diff stops at 512 bytes or 8 lines (§1.8).

**Rewrites that destroy anchors**
- Copilot in Word may drop comments on paragraphs it rewrites (secondary, §7.2).
- Paragraph delete-and-reinsert loses Docs comments (docspan #92).
- An AI editor's founder positions surgical small edits against whole-passage rewrite (https://news.ycombinator.com/item?id=47477339).

---

## 9. Comparison table

| Tool | Edits land in | Review unit | Accept / reject | Revert by turn | Batch comments → agent | User edits during turn | Prose-friendly diff? |
|---|---|---|---|---|---|---|---|
| **Zed agent** (GPL) | Live buffer, saved; one diff base per buffer per thread | Line hunk; multibuffer "Review Changes" or inline per file | Keep / Reject per hunk, Keep All / Reject All, undo of last reject | Restore Checkpoint = git checkpoint of whole tree (overwrites later user edits [INFERENCE]) | No (composer only) | Non-overlapping edits folded into base; overlapping ones join the agent hunk; dirty-buffer prompt; mtime check | Word diff only for hunks ≤8 lines / ≤512 B |
| **Zed + external ACP agent** | Agent's own disk writes | None ("edits are final") | None | Agent-dependent | No | Not tracked | — |
| **Cursor** (closed) | Disk, as it works | Hunk inline; file in Review pane; session | Accept/reject hunk, per file, Keep All / Undo All | Checkpoints restore files, messages kept | No local batch; Bugbot on PRs | Model told via prompt diff; "a guideline, not a hard rule" | Line diff; split/unified |
| **VS Code Copilot**, local harness (MIT) | Disk, marked pending | Hunk (Keep/Undo), file, all; staging = keep | Keep / Undo; auto-accept timer | Checkpoint per request; restore drops later requests; Redo; edit prompt reverts | — | Undocumented; stale-diff overwrite bugs | Line diff; word wrap option |
| **VS Code Agents window** | Session folder or worktree | File (Mark as Reviewed); no per-edit Keep/Undo | Commit / Merge / Discard | Checkpoints | **Yes: Add Feedback ×N → Submit Feedback; comments auto-resolve; works on Markdown** | Isolation | Markdown Locked mode for feedback |
| **Claude Code** (closed) | Manual: proposal before write; acceptEdits/auto: disk | Per change in IDE proposal diff; otherwise git diff | Accept/Reject per change before write; edit the proposal | `/rewind`: code / conversation / both; misses Bash, subagent and external edits | Plan-mode inline comments (VS Code) | Exact `old_string` match against current text | IDE diff (line) |
| **Codex app/CLI** (Apache-2.0) | Local worktree (sandboxed) or cloud task → PR / `git apply` | Git hunk / file / all; scopes incl. Last turn | Stage = accept, revert = reject | No `/undo` (removed); git | Inline line comments + explicit follow-up message | Pane mixes user and agent changes (git scope) | Line diff |
| **GitHub PR + Copilot agent** | Branch commits | Line range / file | Approve / Request changes; suggestions committed in batch | Revert commits | **Yes: Start a review → Submit; Copilot acts on whole review; Add to batch** | Branch isolation; comments go outdated | Line diff (rich diff for prose files) [INFERENCE: not verified here] |
| **Delta** (closed) | Per-thread isolated clone | File + Seen; Last Turn base | Pull / push changes (no per-hunk) | Revert conversation to cursor (conversation + files) | **Yes: type on selection → queued comments sent with next message** | Isolation | Line diff |
| **Google Docs + Gemini** | Proposal (suggestion), not applied | Each contiguous span | Accept/Reject per suggestion; all, with preview | Version history | Comments, not batched to AI | Live co-editing; orphaned comments kept | **Inline coloured insert / strike in place** |
| **Word + Copilot** | Direct (tracked only if Track Changes on) | Each change | Per change, all shown, all; hover preview | Version history | No | Comments deleted with their anchor | **Inline markup; Simple Markup view** |
| **Notion AI** | Proposal block | Whole AI output | Accept / Discard / Try again | Page history; agent runs "reversible" | No | — | Not documented |

---

## Implications for pile

These map the evidence onto pile's invariants:
- I1: the file is the bytes.
- I2: every change is a transaction.
- I6: undo restores bytes exactly.
- The edit log and Ask quotes carry an edit-log sequence number (`PLAN-v0-ask.md:72-73`).

### A. Where agent writes land

1. **pile's own agent: write to the real file through the editor, live, and mark the edits unreviewed.** This is Zed's ActionLog idea, not a proposal copy.
   - Every write is a `Transaction` whose origin is `Agent { thread, turn, tool_call, skill?, model }`. It is minimal, computed by diffing the agent's intended text against the current snapshot, as Zed's `write_text_file` does (`acp_thread.rs:7111-7147`).
   - Writes go in the edit log like any other change.
   - Why live rather than a proposal: for a person working on their own note, seeing the page change is the point. Every coding tool except Claude Manual and Delta went this way. pile already owns the only writer, so the bugs that make "live" dangerous elsewhere do not exist here: external disk writes racing the editor, stale snapshots replayed later.
2. **External ACP agents (Claude Code, Codex, pi…): give each thread a workspace and import its changes.**
   - Zed's maintainer says ACP's fs-callback route is gone in v2 and was barely adopted (§1.1). pile cannot rely on an external agent calling back into its editor.
   - Run the agent in the per-thread APFS-clone workspace (`delta-local.md` §6), sandboxed so it cannot write `~/Pile`.
   - pile watches the workspace. Each file change becomes a **pending ChangeSet against the baseline**.
   - "Bring in" applies it through the editor as an `Agent{…}` transaction. If the page moved since the baseline, the ChangeSet is mapped through the user's changes; overlapping hunks are shown for a decision, never merged silently. This is the bring-back merge in `delta-local.md` §6.
3. **One review surface for both.** The thread view's diff is "what this thread contributed to each file" either way. A badge per file says **in page** (pile's agent, already applied) or **waiting** (external workspace, not yet brought in). Keep, Reject and comments behave the same.
4. **Pre-write approval only where it is earned.** Use Claude Manual-style approval only for files outside `~/Pile` or files the user marks protected (cf. VS Code `chat.tools.edits.autoApprove` globs). Do not make it the default: Claude made auto the default and documents post-hoc review for acceptEdits (§4.1).

### B. The thread view's diff

1. **Diff base selector: Thread (default) / Last turn / Since I last looked.**
   - Delta has Last Turn (§6); Codex has Last turn (§4.2); GitHub and VS Code unmark Viewed and Mark as Reviewed when a file changes again.
   - pile computes these from the edit log: the agent-origin changes of this thread, or of turn N, mapped to now. No snapshots are needed.
2. **The hunk is the markdown block, not the line.**
   - Align old and new blocks (paragraph, list item, heading, table row, code block), then diff **words** inside a block.
   - Do not copy Zed's 512-byte / 8-line word-diff cap (§1.8): a single-line paragraph routinely exceeds it.
   - Code blocks can fall back to line diff.
3. **Rendering for prose.**
   - Insertions get a tinted background. Deleted words are a hover-to-reveal mark or a margin "before → after" for replacements, not strikethrough walls (Upwelling, Patchwork).
   - Summaries count **words and sentences**, not lines (Patchwork).
   - Offer a "show result only" toggle; this is Word's No Markup and Upwelling's dyslexic-writer case.
4. **Keep full context one keystroke away.** Cursor users rejected a diff that hid the rest of the file and dropped accepted files (§2). Each file section in the thread view expands to the whole page with hunks inline. Clicking a hunk jumps to it in the page.
5. **Controls.**
   - **Keep / Reject per hunk**, per file, and **Keep all / Reject all**, with **preview before all** (Docs, Word hover preview).
   - **Undo reject** for every reject, not just the last (Zed keeps only the last, `action_log.rs:44-49`).
   - Keyboard: next and previous hunk, keep, reject (Zed's set, §1.5).
   - Keep never needs an action to be "real": the bytes are already in the page. Keep only clears the unreviewed mark, as in Zed and VS Code.
6. **The reviewed state is derived from the edit log, not stored as diffs.**
   - The worst bugs in Cursor and VS Code come from persisted pending-review blobs replayed after restarts, updates or user edits (§8).
   - pile persists only `(thread, file, kept_up_to_seq)` and per-hunk "kept" marks as edit-log ranges. The diff is recomputed from the log on open.

### C. User edits and agent edits interleaving

1. **Authorship is per change and exact, because pile owns the log.** Zed has to *guess* (anything not via `buffer_edited` is "User"), and gives up on created files (`action_log.rs:784-791`). pile records the origin on every transaction.
2. **Reject inverts only agent-authored spans.**
   - If the user typed inside an agent hunk, Reject removes the agent's text mapped through the user's later edits and leaves the user's characters.
   - Where the two overlap irreducibly (the user edited inside text the agent inserted), show the hunk as **mixed** and ask. Never silently revert user bytes, as Zed's row-range reject would (§1.3).
3. **Separate undo stacks per origin.**
   - Page ⌘Z undoes *your* edits.
   - Agent transactions enter the page history as `addToHistory=false`. CM6 then **maps** the user's undo events through them instead of undoing them (`~/ref/codemirror/commands/src/history.ts:71-72`, `:168-169`; `state/src/transaction.ts:279-281`, MIT; pile's D6 is a port of this).
   - Agent edits are undone from the thread: Reject hunk, Revert turn.
   - This avoids VS Code's Ctrl+Backspace "revert everything" collision (#248041), and a background agent's paragraph disappearing on the user's ⌘Z.
   - [INFERENCE] Possible exception: a one-shot edit the user just asked for while focused on the page, where ⌘Z right after it should undo it. Decide by a test, not by default.
4. **Stale-base guard at write time, not in the prompt.**
   - Every agent write carries the edit-log seq it read at. pile maps the agent's edit through user changes since then.
   - If the target range was touched by the user since, **reject the tool call** with a "re-read" error. This follows Zed (`edit_session.rs:970-982`) and Claude Code's exact-match rule, and is the opposite of Cursor's "a guideline, not a hard rule".
   - Content-anchored edits (`old_text` → `new_text`) are preferred over offsets for the model-facing tool.
5. **Concurrent threads on one file.** Each thread's diff counts only its own origin. Another thread's edits look like "someone else's" changes and are mapped through like user edits. The stale-base guard applies between threads too.

### D. Revert by turn

- **Revert turn N = invert that turn's agent ChangeSets, mapped through everything after them** (selective undo).
- Hunks that later edits overlapped are listed for a decision.
- This is strictly better than whole-tree snapshot restore (Zed git checkpoint; Cursor, VS Code, Claude), all of which overwrite later user edits or miss non-tracked writes (§1.6, §4.1).
- Offer Claude's three-way split: **revert files / rewind conversation / both**. Editing an earlier message should offer "revert this turn's edits too", not auto-keep earlier turns as Zed does (`thread_view.rs:2378-2412`).
- External-workspace threads revert by resetting the workspace to the baseline plus the replayed diff up to turn N−1 (`delta-local.md` §6).

### E. The comment queue (Delta's model, with what others learned)

1. **Anywhere you can select, typing starts a draft comment.** That covers the diff (both sides), the transcript and the page.
   - It is Delta's flow (§6). VS Code's Agents window shows it works on Markdown (§3).
   - Explicit key as well (Delta `Cmd+Opt+M`). Esc on an empty draft cancels.
2. **Drafts are pending and private** (GitHub "Start a review"). They show as chips above the composer ("3 comments"), are editable, and can be discarded one by one or all ("Discard review").
3. **One send carries all drafts plus the optional message.** Send means "do these", so do **not** copy Codex's "comments are only guidance, also write a follow-up" step (§4.2).
   - Batching exists to stop the agent starting on the first comment before you finish (GitHub/Copilot docs, §5).
   - Sending a single comment immediately stays possible (GitHub "Comment").
4. **Serialisation to the agent**: each comment goes as a numbered item with:
   - file path, side (old / new / transcript), line and block numbers;
   - the **quoted text plus a little context**;
   - the user's words.
   - The agent can then cite "#2" in replies, and pile links each reply back to its comment (Delta).
5. **Resolution.** The agent marks each comment *addressed / answered / declined* through a tool. Addressed comments collapse to a gutter mark (Delta) rather than disappearing (VS Code). The user can **Resolve** or **Reopen** (GitHub).
6. **Suggestions in comments.** Allow a comment that is itself replacement text (GitHub ```` ```suggestion ````). In pile that is just "edit the agent's text in the diff and send", and Claude Code tells the model when the user edited its proposal (§4.1). Applied directly by the user, it is a user-origin edit.
7. **Review verdicts are optional.** Delta and GitHub have Approve / Request changes. For notes, "Keep all + close thread" is enough. Don't add a verdict ceremony in v1 [INFERENCE].

### F. Anchoring that survives later edits

1. **Store two anchors per comment, as GitHub does:**
   - `original = (file_id, seq_at_creation, byte_range, side, quoted_text, context_before/after)`, immutable;
   - `current = byte_range`, maintained by mapping through every later ChangeSet with `assoc` at the edges (pile's D3/D5 mapping).
   - Transcript comments anchor to `(thread, entry_id, range)`, which is immutable.
2. **States:**
   - *live*: mapped; the range is untouched or only shifted.
   - *outdated*: a later change touched the range. Show the original quote and the diff since. Keep the comment.
   - *orphaned*: the range was fully deleted. Show "text removed" with the quote, as Docs' "Original content deleted" does, never Word's silent deletion (§7.2).
3. **Changes made outside pile** (another editor, sync) arrive as whole-file diffs. Map through the minimal diff. If that fails, re-find the quote by text, as Ask quotes are today (`PLAN-v0-ask.md:36`). Mark re-found anchors as such.
4. **Discourage paragraph-wide rewrites.** Give the agent an edit tool that targets the smallest span (old_text → new_text). A whole-paragraph replace destroys anchors (Copilot in Word, docspan #92) and floods the diff. The minimal-ChangeSet step (A.1) already turns whole-file writes back into minimal edits.

### G. Attribution ("who wrote what")

- The edit log is the source of truth: each change has an origin (user, or agent with thread, turn, skill and model).
- A toggle shows a **blame tint** in the page: agent text tinted by thread, hover for "written by <skill/agent> in <thread>, turn 3, kept". This answers Upwelling's "indistinguishable once accepted" problem without leaving marks in the file (I1).
- Don't encode attribution in the file (no CriticMarkup or HTML comments) [INFERENCE]. The file must stay the user's plain markdown.
- Keep it per-origin colour, not per-change cards. Docs' per-span cards clutter the margin (Upwelling, §7.1).

### H. Persistence, finding threads, background runs

- The thread file (`.pile/threads/<ulid>.jsonl`) gains entries for agent transactions (by edit-log seq), comments (both anchors, state) and review marks.
  - The thread view rebuilds its diff from the log, so reopening after a crash or update cannot replay stale diffs (the Cursor and VS Code failures, §8).
- Find threads by file: a page lists threads that touched it, with an unreviewed count. Zed's sidebar groups by project with status (§1.7); Delta's Seen counter is `3/17`.
- **Triggered and background runs** (Copilot coding agent on review submit, Cursor Agent Review after each commit, Bugbot on PR) should:
  - always create a thread;
  - write only through the same paths (A.1 or A.2);
  - leave hunks unreviewed;
  - surface an unreviewed badge on the page and in an inbox.
- Never auto-keep. If any auto-accept setting exists (VS Code `autoAcceptDelay`, Cursor "Should Auto Accept Diffs"), it must be visible and per-thread, because silent acceptance "severely undermines trust" (Cursor 152233).
- Require an explicit trigger phrase or button before a background agent acts on comments: Copilot's `@copilot` rule (§5) avoids notes being taken as commands.

### I. What to avoid

1. Whole-tree snapshot restore as the only undo-by-turn (Zed, Cursor, VS Code, Claude): it overwrites user edits and misses untracked writes.
2. Persisting pending-review state as diffs or snapshots and replaying it later (Cursor 168872, VS Code #265794, #307439, #340829).
3. Reject implemented as "write the old rows back" over a region that contains user typing (Zed `action_log.rs:815-888`).
4. Protecting user edits through the prompt only (Cursor 158451).
5. Line-granular or capped word diffs for paragraphs (§1.8, §8). Strikethrough walls (Upwelling).
6. Hiding full context, or dropping accepted files from view without a way back (Cursor 145154).
7. Git as the accept/reject substrate (Codex staging-as-accept #5082, VS Code staging = keep). `~/Pile` may not be a git repo, and staging has side effects.
8. Deleting comments when their anchor text goes (Word). Making a typed comment depend on a follow-up message to take effect (Codex).
9. Mixing feedback for the agent with comments meant for people. VS Code keeps "Add Feedback" (agent) separate from "Add PR Comment" (GitHub) (§3). pile's comments are for the agent unless explicitly made into page notes.
10. Assuming external ACP agents will write through pile (§1.1): plan for workspace import from day one.
