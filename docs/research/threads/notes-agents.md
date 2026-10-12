# Threads research: agents in notes apps, authorship, prose diffs, comments in markdown

Research snapshot, 2026-10-12, for pile's **threads** design: a thread view separate from the page, the diff of
what the thread changed, Delta-style queued comments, and agent edits that land through pile's editor (undoable,
logged, attributed).

**Conventions.** Every claim has a URL or a `repo/path:line` at the commit listed in §8. `[INFERENCE]` marks my
own reasoning or anything I did not observe. Repos were cloned or read under `~/ref/`. Nothing was launched and
no app data was read. The probe under §3.4 is kept in `probes/prose-diff/` (`cargo run`,
`cargo run --bin sent`).

---

## 0. Findings in brief

1. **None of the four Obsidian agent plugins puts agent edits into Obsidian's undo history.** Agent and tool edits
   go to disk directly (Claudian, Agent Client) or through `vault.modify`/`adapter.write` (Copilot, Smart
   Composer). Only the small *selection rewrite* flows use editor transactions (Claudian inline edit, Copilot quick
   command). None of them attributes text. (§1)
2. **Two of the four implement ACP `fs/write_text_file`, and both write the whole file with no undo.** Copilot
   uses `adapter.write` and Claudian's OpenCode path uses `fs.writeFile`. Agent Client advertises `false` and stubs
   both handlers. Zed's Claude Code ACP adapter has no code path that sends Claude's Edit/Write through the client.
   It reports diffs after the fact. So **advertising the capability won't route external-agent writes through
   pile's editor**: pile must diff what the agent wrote on disk, or give it a workspace. (§1.6)
3. **Per-hunk review exists only where the plugin owns the edit.** Copilot's ApplyView and Smart Composer's
   ApplyView offer per-block accept/reject, and both sit on top of whole-file rewrites. Copilot adds word-level
   highlighting inside changed lines. Smart Composer has Current/Incoming/Both. Zed's agent panel has per-hunk
   keep/reject plus whole-turn "Restore Checkpoint". (§1, §1.6)
4. **Attribution without polluting markdown:** iA Writer is the one shipping precedent in plain text. It stores
   grapheme ranges per author in a hashed block at the **end of the file**, writes no inline markup, warns when
   outside edits invalidate the ranges, and strips the block on export. Every other app keeps provenance outside
   the text: in history (Google Docs, Notion, Patchwork) or on a server (Grammarly). Or it keeps none after
   accept (Notion inline, Craft, Capacities, Mem). (§2)
5. **For prose, the sources agree on word-level diff** (Fraser, Scrivener "By Word", Word's word-level Compare, git
   `--word-diff`), with a coarser paragraph/sentence view for big changes. Upwelling and Patchwork: per-character
   suggestion clutter is the main complaint; grouped changes with a summary work better. (§3)
6. **Rust:** `similar` (Apache-2.0) has word, unicode-word and grapheme tokenizers, line-then-word inline
   refinement (`iter_inline_changes_with_options`, optional semantic cleanup) and five algorithms. `imara-diff`
   (Apache-2.0) is the fast line differ with a per-hunk `latin_word_diff`. `dissimilar` (Apache-2.0, with MIT
   parts) is diff-match-patch with semantic cleanup, character-level only. On a prose probe, `similar` word-level
   reads best. `dissimilar` merges whole phrases but leaves character fragments ("gone[-r-]"). None of the three
   detects moved text. (§3.4)
7. **Notes apps with AI chats:** chats live either in a separate list (Notion, Craft, Mem) or as first-class
   objects/nodes (Capacities "AI Chats", Tana). The best review patterns are Capacities (an Approve/Deny bar per
   proposed edit, undo until the next message) and Craft (Explore = propose vs Execute = direct; ⌘Z undoes the
   whole last assistant action). Others are Notion "suggest edits" (approve each, top to bottom) and Mem
   "Clean Up" (blue/red preview). (§4)
8. **Comments in the file** (CriticMarkup `{>> <<}`, `%% %%`, `<!-- -->`) work but change the user's bytes. Once
   they carry author and time they become JSON inside braces (`{++{"author":…}@@text++}` in Fevol's Obsidian
   plugin). That plugin warns of "a non-zero risk of text being removed". Review comments belong in a sidecar
   (the thread), anchored by position and mapped through pile's own changes, with quote+context as a fallback.
   (§5)

---

## 1. Obsidian agent plugins

### 1.1 Comparison

| | Claudian | Copilot (logancyang) | Agent Client (RAIT-09) | Smart Composer |
|---|---|---|---|---|
| Licence | MIT | **AGPL-3.0** | Apache-2.0 | MIT |
| Conversation | Sidebar `ItemView`; tabs or session sidebar | Sidebar/tab `ItemView`; Agent Mode has a tab strip of sessions | `ItemView` (many), floating window, **in-note code block chat** | One sidebar `ItemView`, sequential chats |
| Agent engine | Claude Agent SDK; Codex/Pi CLIs; OpenCode/Grok over ACP | LangChain tools (legacy); ACP (codex, opencode) + Claude SDK (Agent Mode) | ACP only | Own LLM calls |
| `fs/write_text_file` | OpenCode: yes, `fs.writeFile`; Grok: no | Yes, `vault.adapter.write` | Advertised `false`, stub | n/a |
| Diff shown | Read-only line diff per tool card | ApplyView: line hunks + word highlight; Agent Mode: `- `/`+ ` text | Read-only jsdiff, word-level for 1:1 line pairs | ApplyView: line blocks (vscode-diff, moves on) |
| Accept/reject | Only inline edit (whole replacement) | Per block + Accept/Reject all (writeFile only) | None (agent already wrote) | Per block: Incoming / Current / Both, then Accept |
| Write path | Agent writes disk; inline edit `editor.replaceRange` | `vault.modify`; quick command via CM6 `dispatch` | Agent writes disk | `vault.modify` |
| Undo | SDK `rewindFiles` checkpoints (Claude) | None for agent edits | None | None |
| Chats stored | `.claudian/sessions/*.json` metadata + provider JSONL | **Markdown notes in the vault** with frontmatter | `data.json` index + `plugins/agent-client/sessions/<id>.json` | `.smtcmp_json_db/chats/*.json` |
| Attribution | None | None | None | None |

### 1.2 Claudian (`YishenTu/claudian` @ db3ebf3, MIT)

- **Where:** `ClaudianView extends ItemView` (`src/features/chat/ClaudianView.ts:37`, registered `src/main.ts:103-106`).
  Tabs in compact mode, or a session-manager sidebar in wide mode (`README.md:36`,
  `src/features/chat/AGENTS.md:6`). Session search, pin and archive (`session-manager/SessionSidebar.ts:362-367`,
  `SessionActions.ts:92-94`).
- **Edits shown:** tool cards render a **line-level** diff with 3 lines of context (`src/core/tools/toolDiff.ts:33-40`,
  `rendering/tools/DiffRenderer.ts:23-79`). For the Edit tool there is no real diff algorithm: old_string lines are
  shown as removed and new_string lines as inserted (`toolDiff.ts:166-178`). These cards are informational only,
  with no accept/reject.
- **Inline edit** (selection or cursor): it makes a read-only model call (`src/core/auxiliary/InlineEditService.ts:29-30`).
  The result is shown as a CM6 block widget that replaces the original range (`features/inline-edit/ui/InlineEditModal.ts:113-147`),
  with a hand-rolled line LCS (`:161-203`). Enter accepts and Esc rejects, for the **whole replacement**. A
  stale-source check runs before accept. Accept calls `editor.replaceRange` (`InlineEditModal.ts:~897-907`), so it
  lands in Obsidian's undo history `[INFERENCE: standard Obsidian Editor behaviour]`.
- **Agent writes bypass the editor:** `notifyVaultFileChange` nudges Obsidian after "Direct `fs` writes bypass the Vault
  API" (`src/features/chat/turns/vaultFileChangeNotifications.ts:7-34`).
- **Rewind:** `enableFileCheckpointing: true` (`providers/claude/execution/ClaudeExecutionRequestEncoder.ts:182`). Rewind
  calls `rewindFiles(userMessageId, {dryRun})`, takes a tmp backup and restores it on failure
  (`ClaudeRewindService.ts:77-230`). Modes are `conversation` or `code-and-conversation`
  (`core/execution/RewindableExecutionSession.ts:25`). The confirm dialog warns that files modified outside the agent
  will be overwritten (`ConversationRewind.ts:36-45`).
- **ACP:** advertises fs capabilities only if a delegate supplies them (`src/providers/acp/ACPClientConnection.ts:180-186`).
  OpenCode's delegate writes with `fs.mkdir` + `fs.writeFile` (`OpencodeACPSessionKernel.ts:403-410`, verified).
- **Persistence:** UI metadata only, in `.claudian/sessions` (`core/bootstrap/storagePaths.ts:3-9`,
  `app/storage/ConversationPersistenceStore.ts:39-42`). Transcripts stay in the provider's native store, e.g. Claude
  JSONL (`providers/claude/history/ClaudeHistoryPathResolver.ts:54-55`). There is fork/branch support
  (`core/types/chat.ts:6-10,143`).
- **Selection → chat:** a selection chip plus a persistent CM6 highlight (`shared/components/SelectionHighlight.ts:21-35`),
  sent as `<editor_selection path=… lines=…>` (`core/prompt/editorContext.ts:81-83`). A Quote button on transcript
  text appends a `> ` blockquote to the composer (`input/MessageQuoteController.ts:14-20,173-181`). There is **no
  queued-comment concept**.

### 1.3 Copilot for Obsidian (`logancyang/obsidian-copilot` @ 8da57fb, **AGPL-3.0: ideas only**)

- **Where:** `CopilotView` and `CopilotAgentView` are `ItemView`s (`src/constants.ts:12-22`, `src/main.ts:411-421`).
  Agent Mode keeps a `Map` of sessions with a tab strip (`agentMode/session/AgentSessionManager.ts:192`,
  `agentMode/ui/AgentTabStrip.tsx:19-58`). Messages typed while the agent is busy are queued
  (`QueuedMessageList.tsx`).
- **ApplyView** ("Preview Changes", a new leaf): line diff via jsdiff `diffTrimmedLines(…, {newlineIsToken:true})`
  (`src/tools/ComposerTools.ts:44-82`). Inside a changed block it adds **word-level highlighting** by `diffArrays`
  over `split(/(\s+)/)` (`components/composer/ApplyView.tsx:20-32`), with removed/added lines zipped row by row
  (`:44-87`). Layout is side-by-side or stacked (`constants.ts:754`). Hunks come from `getChangeBlocks`
  (`composerUtils.ts:3-23`).
  - Each block has Accept/Reject/Revert. A global bar defaults undecided blocks to accept or reject.
  - `editFile` passes `simple=true`, which allows **whole-file accept only** (`ComposerTools.ts:478`).
  - Commit is `app.vault.modify(file, newContent)` (`ApplyView.tsx:424`, verified).
  - The tool call blocks on a promise until the leaf closes, and returns accepted/rejected/aborted to the agent.
- **Agent Mode** writes bypass ApplyView. ACP `fs/write_text_file` → `adapter.write(rel, content)` plus a log line
  (`agentMode/acp/VaultClient.ts:52-63`, verified). Its diff is `- old` / `+ new` for every line
  (`agentMode/ui/diffRender.ts:1-8`, verified). The gate is ACP `session/request_permission`.
- **Selection rewrites use CM6 transactions:** `editorView.dispatch({changes, selection})` behind a guard that maps
  the range through intervening changes (`ChangeDesc.mapPos`) and checks the text is unchanged before replacing
  (`src/editor/replaceGuard.ts:8-16,61-72,~113`). This is the right pattern for "the text moved while the model
  was thinking".
- **Persistence:** chats are **markdown notes in the vault** (`copilot-conversations/`, `constants.ts:38,691`).
  Frontmatter holds `epoch`, `modelKey`, `topic`, `tags`. The body has `**user**: …` blocks with `[Context: …]` and
  `[Timestamp: …]` lines (`core/ChatPersistenceManager.ts:258-308,655-669`). Agent chats add `backendId` and
  `sessionId` and carry an `agent__` prefix (`agentMode/session/AgentChatPersistenceManager.ts:36,202-212`). Search
  is **title only** (`agentMode/ui/GlobalRecentChatsSection.tsx:317-321`).
- **Selection → chat:** every selection becomes a context object `{content, notePath, startLine, endLine}`
  (`src/main.ts:867-912`). There is an explicit "add selection to chat context" command (`commands/index.ts:277-309`).

### 1.4 Agent Client for Obsidian (`RAIT-09/obsidian-agent-client` @ 3d069c9, Apache-2.0)

- **Where:** `ChatView extends ItemView` (`src/ui/ChatView.tsx:85`), plus many views (`src/plugin.ts:316-333`), a
  floating chat (`src/ui/FloatingChatView.tsx:71-72`) and an **embedded code-block chat inside a note**
  (`CodeBlockChatView.tsx`, viewTypes at `src/utils/agent-block-parser.ts:51-54`).
- **ACP fs:** initialize sends `fs: {readTextFile: false, writeTextFile: false}, terminal: true`
  (`src/acp/acp-client.ts:431-437`). The handlers return `{content: ""}` and `{}` (`src/acp/acp-handler.ts:194-200`).
  Both verified. Agents edit the disk themselves.
- **Diffs:** jsdiff `structuredPatch` with 3 lines of context (`src/utils/diff-lines.ts:28-30,66-76`).
  `diffWordsWithSpace` is applied only to **1:1** removed/added line pairs; N:M blocks get line colouring only
  (`:128-152`). Display-only, collapsible by line count (`src/ui/DiffRenderer.tsx:114-126`).
- **Permissions:** one button per agent-supplied option (allow_once/always, reject_once/always)
  (`src/ui/PermissionBanner.tsx:6-11,37-72`). Auto-allow is optional and off by default (`plugin.ts:113`).
- **Persistence:** index in `data.json`, capped at 50 with LRU (`session-storage.ts:65-76`). Transcripts in
  `<configDir>/plugins/agent-client/sessions/<id>.json` (`:334-349`). It supports ACP `session/list`, `load`,
  `resume` and `fork` (`acp-client.ts:865-990`).
- **Selection:** tracked passively via the private `editor.cm` ("may silently fail", `src/services/vault-service.ts:432-435`).
  It is sent as `@[[Note]]:from-to` plus ACP `resource` blocks (`src/services/message-sender.ts:278-289,499-503`).
  The selection text is read **from disk, not the buffer** (`:233-263`).

### 1.5 Smart Composer (`glowingjade/obsidian-smart-composer` @ 6b38ab3, MIT)

- **Where:** a single sidebar `ChatView` (`src/ChatView.tsx:20,34`, `src/main.ts:207-212`). Chats are switched
  sequentially via a history dropdown (`components/chat-view/Chat.tsx:158-205,573-598`).
- **Apply:** the model emits `<smtcmp_block>` partial edits with `<!-- ... existing content ... -->` elisions
  (`src/utils/chat/promptGenerator.ts:428-449`). **Apply makes a second LLM call that rewrites the entire active
  file** (`src/utils/chat/apply.ts:32-46,126-175`), using OpenAI predicted outputs where available (`:17-29`). It
  always targets the active file, not the block's `filename` (`Chat.tsx:~283-287`).
- **Diff:** `vscode-diff` `AdvancedLinesDiffComputer`, **line-level** with `computeMoves: true`
  (`src/utils/chat/diff.ts:1-30`). Per-block **Accept Incoming / Accept Current / Accept Both**, prev/next "N of
  M", and a top-level Accept that defaults unresolved blocks to incoming
  (`components/apply-view/ApplyViewRoot.tsx:40-168`). The result is written with `vault.modify`
  (`ApplyViewRoot.tsx:76`, verified).
- **Persistence:** `.smtcmp_json_db/chats/v{schema}_{title}_{updatedAt}_{uuid}.json`
  (`database/json/chat/ChatManager.ts:19-44`). Accept/reject decisions are not recorded.
- **Selection:** "Add selection to chat" sends **whole lines** with start and end line numbers (`src/utils/obsidian.ts:33-56`).
  `@` mentions cover file, folder and vault; URLs auto-link (`chat-input/plugins/mention/MentionPlugin.tsx`).

### 1.6 External agents over ACP: who actually calls `fs/write_text_file`?

- The ACP spec says the fs methods "enable Agents to access unsaved editor state and allow Clients to track file
  modifications made during agent execution". `fs/read_text_file` includes "unsaved changes in the editor".
  Agents "MUST NOT" call a method the client did not advertise
  (https://agentclientprotocol.com/protocol/file-system).
- Tool calls can carry `diff` content `{path, oldText, newText}` and `locations` for follow-along
  (https://agentclientprotocol.com/protocol/tool-calls, "Diffs", "Following the Agent").
- **Zed's Claude Code adapter** (`~/ref/claude-code-acp` @ fe8b69e):
  - It *exposes* `writeTextFile` passthroughs (`src/acp-agent.ts:2236-2238,8344-8347`), but a grep of `src/`
    (excluding tests) finds **no caller** that routes Claude's Edit/Write through it.
  - The Write reporter sends a `diff` built from the tool input or from the PostToolUse hook
    (`src/tool-calls/reporters/file-edit.ts:21-53`).
  - A turn-level "agentFileChangeReport" extension lists changed files using the SDK's
    `rewindFiles(promptUuid, {dryRun: true})` (`src/file-change-audit.ts:128-156`).
  - So Claude Code writes the disk and *tells* the client afterwards `[INFERENCE from the absence of a caller;
    Codex/fx/pi adapters not checked]`.
- **Zed's agent panel** (docs, GPL code, ideas only), https://zed.dev/docs/ai/agent-panel:
  - "Review Changes" opens a multibuffer of all changes. You "can accept or reject each individual change hunk, or
    the whole set".
  - Inline per-file review overrides the git diff while active (`agent.single_file_review`).
  - "Restore Checkpoint" appears on every message that edited files, "even if you interrupt the thread midway
    through an edit".
  - Add a selection to the thread with `cmd->`.
  - A separate git worktree isolates two threads that might edit the same files.

---

## 2. Authorship and provenance of text

### 2.1 iA Writer Authorship: the plain-text precedent

- **What it does:** it marks text as Human, AI-generated or Reference.
  - Human is shown in subtle tones, AI with "a colorful gradient", and Reference dimmed.
  - Typing is attributed to you once Authorship is enabled for a document.
  - "Paste as {author}" and "Mark Selection as {author}" assign other authors.
  - A per-document popup lists authors with **character counts**.
  - Source: https://ia.net/writer/support/editor/authorship/authorship-mac
- **Manual by design:** "The only person that can safely discern human from artificial text is the person writing…
  There's no fancy ghost doing this for you" (https://ia.net/topics/ia-writer-7).
  - It detects ChatGPT/LM Studio transcripts ("You"/"ChatGPT" prefixes) and offers to mark them.
  - "Paste Edits From" diffs pasted text against the selection and attributes only the changes (same post). That
    is a diff-based attribution step, the same operation pile would do for external agent writes.
- **Storage:** "iA Writer stores author related metadata at the end of a file… tucked out of view in Writer's
  editor, but is visible when the file is opened in other text editors". The file icon shows a blue Ⓐ.
  "automatically strips author metadata on export". "Disable" removes all authorship data from the file
  (authorship-mac page above).
- **Why at the end of the file and not inline:** "We experimented with authorship markup directly in text. The markup
  always got in the way when editing because every other word can have a different author… We store Authorship
  as a separate block at the end of a file" (https://ia.net/topics/ia-writer-7;
  `~/ref/Markdown-Annotations/README.md:11-13`).
- **Format (Markdown Annotations v0.2, `~/ref/Markdown-Annotations/README.md` @ f67628f):**
  ```
  ---
  Annotations: 0,95 SHA-256 1132bf5e376a605f5beed4b204456114
  @Human: 0,20 33,4 45,6 62,4
  &AI: 20,13 37,8 51,11 66,29
  ...
  ```
  - The block is `---` … `...` (`:32-38`).
  - The first line is a **hash annotation**: a range plus a SHA-256 of that text, truncated to 20–64 hex chars. It
    validates the ranges, and covering only the annotated range "allows tools that do not support annotations to
    append text at the end" (`:53-61`).
  - If the hash fails, tools "should warn users that annotations may be misplaced… Users must choose to discard or
    keep the annotations before continuing editing" (`:67-69`).
  - Author key sigils: `@` human, `&` AI, `*` reference, plus a name and an optional `<identifier>` (`:71-87`).
  - **Ranges are grapheme-cluster indexes**, "to ensure that annotations remain valid regardless of environment or
    file encoding" (`:94-100`).
  - There is no LICENSE file in the repo. iA asks: "While the format is open, avoid cloning our work… Design it
    yourself" (`:26-28`).
- **Cost for pile `[INFERENCE]`:**
  - The block is still bytes in the user's file. It is visible in every other editor, and on GitHub it renders as
    a horizontal rule followed by text.
  - Any edit outside pile invalidates the hash, by design.
  - Grapheme indexes force pile to re-segment the whole document on every load, while pile works in UTF-8 byte
    offsets (PLAN-editor I3).
  - It conflicts with invariant I1 only if pile writes it unasked. As an **opt-in export** it is fine.

### 2.2 Other tools

- **Grammarly Authorship** (https://support.grammarly.com/hc/en-us/articles/29548735595405):
  - Categorises text as typed, pasted from a browser source, pasted from unknown, AI-generated, or edited by
    Grammarly's own features. It works by watching the clipboard and keystrokes.
  - The report has analytics, colour-coded text and a **replay**.
  - Data is stored "on our secure servers… up to 10 years". Provenance lives entirely off-document, on a server.
- **Google Docs:**
  - Version history shows "who updated the file and their changes". Versions are grouped, and named versions (up
    to 40) are never merged. Revisions "may occasionally be merged".
  - "Show editors" (select a range → right-click) is Workspace-paid only.
  - Source: https://support.google.com/docs/answer/190843;
    https://workspaceupdates.googleblog.com/2021/05/view-more-context-on-google-docs-edits-with-show-editors.html
  - **Compare documents** creates a third doc showing the differences as suggested edits "labeled with the name
    defined in the **Attribute differences to** field" (https://workspaceupdates.googleblog.com/2019/06/compare-docs.html).
  - Gemini "will show suggestions directly in your document", with "Accept suggestion" per change plus Accept
    all/Reject all (https://support.google.com/docs/answer/13447609). The official help does not describe
    per-editor colours in "show changes"; Upwelling describes them (§3.2).
- **Microsoft Word / Copilot:**
  - Compare has "Show changes at: Character level / Word level" (`wdGranularity` enum:
    https://learn.microsoft.com/en-us/office/VBA/api/word.wdgranularity).
  - Copilot rewrite offers Replace / Insert below / Regenerate
    (https://support.microsoft.com/en-us/word/copilot/edit-rewrite-content).
  - A Microsoft Q&A answer says Copilot's edits are tracked if Track Changes is on, but Copilot may drop comments
    anchored to paragraphs it changes (https://learn.microsoft.com/en-us/answers/questions/5879482/word-and-copilot,
    an AI-generated answer, so weak).
  - No source says tracked Copilot edits are labelled as AI `[NOT FOUND]`.
- **Lex:** a "Show AI-written text" toggle renders AI text in blue. Checks highlight issues, and you accept or reject
  each suggested rewrite. "Ask Lex" answers in an **inline comment thread** on the selection.
  - Sources: https://www.techforword.com/blog/best-ai-word-processor-writing-tips (third-party, Jun 2025);
    https://lex.page/read/eadb4302-89f2-46bb-87f2-e46bbcabfb66.
  - How the marking is stored or exported is not documented `[NOT FOUND]`.
- **Notion / Craft / Ghost:** provenance exists only at the review step.
  - Notion inline AI: "accept or discard changes, or try again" (https://www.notion.com/help/notion-ai-faqs).
  - Version history shows "who made each change" (https://www.notion.com/help/duplicate-delete-and-restore-content).
    No first-party source says agent edits are labelled as AI `[NOT FOUND]`.
  - Craft documents no authorship marking (https://support.craft.do/en/ai-assistant/editing).
  - Ghost's changelog has no native AI writer (https://ghost.org/changelog/tag/new/).
- **Ink & Switch Patchwork, AI bots (2024):** "an AI bot for a style guide makes changes as another collaborator… It
  puts changes on a branch, which you can choose to partially or completely merge… Once you accept edits from a
  bot, the history timeline also shows which edits came from the bot". Variants where "the bot leaves comments
  with edit rationale" were "helpful for understanding whether to accept a particular edit"
  (https://www.inkandswitch.com/patchwork/notebook/2024-version-control/07/, verified).

### 2.3 How they keep attribution without polluting the text

| Approach | Who | Where provenance lives | Survives outside edits? |
|---|---|---|---|
| Block at end of file, ranges + hash | iA Writer | In the file, after the text | No: the hash detects it and the user must keep or discard |
| History / per-change author | Google Docs, Notion, Patchwork | The app's revision store | Yes, inside the app |
| Server-side event log | Grammarly | Vendor servers | Only for tracked documents |
| Inline markup with metadata | CriticMarkup + Fevol extension (§5) | In the text | Yes, but the text is no longer clean |
| None after accept | Notion inline, Craft, Capacities, Mem, all four Obsidian plugins | Nowhere | n/a |

`[INFERENCE]` pile already has the third column's best option. The edit log records every change as byte ops with a
`src`, and `agent` is already planned as a source (`docs/PLAN-v0-edit-log.md:66-85`). Authorship can therefore be
a **projection of the log**, a "blame" computed by replaying ops, rather than something stored in the file.

---

## 3. Prose diff UX

### 3.1 Granularity: what the sources say

- **Neil Fraser, "Diff Strategies"** (https://neil.fraser.name/writing/diff/):
  - Word-level suits English prose, line-level suits code, and character-level suits binary/DNA.
  - Minimal character diffs are full of "semantic chaff", which is removed by splitting short equalities.
  - Semantic alignment slides edits to boundaries, scored as punctuation < whitespace < line break < blank line.
  - Move operators (Heckel) read better than delete+insert for relocated blocks.
- **diff-match-patch:** `diff_cleanupSemantic` should be applied to "any human-readable diff". Its example is that
  "mouse"→"sofas" should be one replacement, not interleaved letters
  (https://github.com/google/diff-match-patch/wiki/API). Word and line mode work by mapping units to chars
  (https://github.com/google/diff-match-patch/wiki/Line-or-Word-Diffs).
- **Scrivener snapshots** offer three levels (https://www.literatureandlatte.com/blog/how-to-manage-compare-and-restore-snapshots-in-your-scrivener-projects,
  verified):
  - **By Paragraph** ("for longer changes").
  - **By Clause** ("any changes made within a clause or sentence will show the entire clause as modified… changes
    to dialogue").
  - **By Word** ("minor changes and copyedits").
- **Word Compare:** character or word level (enum above). **git:** `--word-diff`, `--word-diff-regex`,
  `--color-words`. git's word diff runs within line hunks, so it "may produce a larger diff than a dedicated
  word-diff tool" (https://git-scm.com/docs/git-diff).
- **Draftback** replays Google Docs' realtime increments ("hello" may arrive as h+e+l+l+o or he+llo) and is used to
  see blocks that appeared faster than typing (https://draftback.com/). It is the "replay" form of history.
  **Ulysses** has backups and restore but no compare `[NOT FOUND]` (https://help.ulysses.app/en_US/the-library/backups).

### 3.2 Research on showing changes to writers (Ink & Switch)

- **Upwelling (2023)** (https://www.inkandswitch.com/upwelling/):
  - Track Changes/Suggestions become unreadable when heavily edited. One writer said: "I have to accept all of
    them and read it".
  - Docs/Word make every consecutive character run its own suggestion. Upwelling groups edits into **titled
    drafts**, reviewed and merged as a unit.
  - Insertions get a light background. Deletions show a small mark, with the deleted text **on hover** rather than
    strikethrough. Author colours.
  - Tracking is always on, and "Show Changes" is a view toggle, not a mode.
  - Per-change reject inside a draft was not built (mockup only).
  - Stated gap: no comments inside the compare view.
- **Patchwork notebook (2024)** (https://www.inkandswitch.com/patchwork/notebook/2024-version-control/):
  - Prose diffs are noisy. Hover-to-show-deleted and a **minibar** of where the changes fall were the favourites.
  - "before → after" in the margin beats strikethrough.
  - "Character count isn't the right metric for prose; word/sentence counts are better".
  - **"Formality on demand"**: edit directly and group or annotate later. The owner reverts rather than approves.
  - **AI-written summaries of edits were "more successful than any of our other diff visualizations"** (entry 09).
- **Notes apps:**
  - Mem "Clean Up" previews suggested changes in blue and removals in red strikethrough before accepting
    (https://help.mem.ai/features/clean-up).
  - Notion's "suggest edits" mode makes you "move top to bottom to approve each one… great when you need line-level
    changes, like a pass for grammar" (https://www.notion.com/releases/2026-08-28, verified).

### 3.3 Moved paragraphs

- Of the diffs read here, only `vscode-diff` (Smart Composer, `computeMoves: true`, `src/utils/chat/diff.ts:23-30`)
  and Fraser's survey address moves. None of `similar`, `imara-diff` or `dissimilar` detects moves (probe below).
- `[INFERENCE]` For prose, a cheap move pass is enough. After a paragraph-level diff, pair deleted and inserted
  paragraphs whose normalised text is equal (or ≥ 0.8 similar by `similar::TextDiff::ratio`, `mod.rs:1035`), and show
  them as "moved" with an inner word diff.

### 3.4 Rust crates (checked in source; all permissive)

**`similar` 3.2.0** (`~/ref/similar` @ 96993d9, Apache-2.0, `Cargo.toml:3,11`)
- **Tokenizers:**
  - `diff_lines` (`src/text/mod.rs:460`).
  - `diff_words`, which splits into whitespace and non-whitespace runs (`:502-514`, doc example `:487-500`).
  - `diff_chars` (`:544`).
  - `diff_unicode_words` and `diff_graphemes`, behind the `unicode` feature, which pulls in
    `unicode-segmentation` (`:591,643`; `Cargo.toml:27,40`).
  - `diff_slices` takes any pre-tokenised `&[&str]`, e.g. sentences (`:681`).
  - Shorthands `TextDiff::from_words` etc. (`:887-955`).
- **Configuration:** `algorithm`, `timeout`/`deadline` (`:382-403`). Algorithms are Myers (default), MyersRaw,
  Patience, Lcs, Hunt and Histogram (`src/types.rs:110-131`).
- **Inline refinement** (feature `inline`):
  - `iter_inline_changes_with_options(op, InlineChangeOptions)` (`mod.rs:1190`) does line diff first, then
    emphasises changed words inside replaced lines.
  - `InlineChangeOptions` defaults are Patience, `Auto` mode (unicode words if available), `min_ratio` 0.5, and
    `semantic_cleanup` off. Semantic cleanup is "boundary shifting and overlap extraction intended to improve
    human readability" (`src/text/inline.rs:37-100`; `cleanup_semantic_lossless` `:541`).
- **Utilities:** `TextDiffRemapper` maps token diffs back to source slices (`src/utils.rs:106-157`). `grouped_ops(n)`
  gives hunks with context (`mod.rs:1062`). `ratio()` gives similarity (`mod.rs:1035`).

**`imara-diff` 0.2.0** (`~/ref/imara-diff` @ f02e46a, Apache-2.0)
- Histogram (recommended), Myers and MyersMinimal (`src/lib.rs:176,292-296`).
- `postprocess_lines` applies git's indent heuristic (`:353`).
- `Hunk::latin_word_diff` re-diffs a hunk's lines as words with Myers, reusing allocations (`:417-490`). This is
  git's "line hunk then words" model, with the same limitation git documents.

**`dissimilar` 1.0.11** (`~/ref/dissimilar` @ cab43ff)
- A single `diff(&str, &str) -> Vec<Chunk>` (`src/lib.rs:129`). Character-level Myers, then
  `cleanup_char_boundary`, `cleanup_semantic` and `cleanup_merge` (`:136-138`). It is a port of Google's
  diff-match-patch, the library "built in 2006 to power Google Docs" (`README.md:14`).
- Licence: Apache-2.0 for the port, with Rust-specific parts also MIT (`README.md:45-58`).
- No tokenizer or timeout option in the public API (`lib.rs:25-32`).

**Probe** (`probes/prose-diff/`, local path deps above). Edit: "The cat came back the very next day. We
thought he was a goner." → "The cat returned the next morning. We thought he was gone for good."

```
similar from_unicode_words:
The cat [-came-][- -][-back-]{+returned+} the [-very-][- -]next [-day-]{+morning+}. We thought he was [-a-]{+gone+} [-goner-]{+for+}{+ +}{+good+}.
similar inline (line pair, UnicodeWords; identical with semantic_cleanup on):
old: The cat [-came back-] the [-very -]next [-day-]. We thought he was [-a-] [-goner-].
new: The cat {+returned+} the next {+morning+}. We thought he was {+gone for+} {+good+}.
dissimilar:
The cat [-came back the very next day-]{+returned the next morning+}. We thought he was [-a -]gone[-r-]{+ for good+}.
similar from_chars:
The cat [-c-][-a-][-m-]{+r+}{+e+}{+t+}{+u+}{+r+}{+n+}e{+d+} [-b-][-a-][-c-][-k-][- -]the…
```

- **Word-level `similar` is the most legible.** Adjacent word changes still need merging for display: "came back"
  arrives as three tokens. The inline API does this merging already.
- **`dissimilar` over-merges.** It turns a whole clause into one replacement and leaves a fragment ("gone[-r-]").
  That is good for a "sentence changed" summary and bad for reading.
- **Sentence moves:** with sentences split by `unicode-segmentation::split_sentence_bounds` and diffed with
  `from_slices`, a moved sentence shows as delete+insert. Trailing whitespace ("door.\n" vs "door. ") also defeats
  equality, so tokens must be compared trimmed. Word-level Patience shows the move as a long insertion plus a long
  deletion (`src/bin/sent.rs` output).

`[INFERENCE]` Use `similar`:
- Paragraph-level (block) ops first.
- Inside changed paragraphs, `diff_unicode_words` with adjacent-change merging.
- A sentence-granularity view by `diff_slices` over trimmed sentences.
- `deadline` set so a huge rewrite degrades to a paragraph replace.

---

## 4. Notes apps with AI threads

| App | Where chats live | Tied to | How AI writes into notes | Provenance | Triggered runs |
|---|---|---|---|---|---|
| **Capacities** | Auto-saved **"AI Chats" objects**: taggable, linkable, appear in backlinks of context objects, full-text searchable down to the message | Context per message via @ | Copy / replace selection / append. Agentic: preview + **Generate/Deny/Approve** bar; Auto-approve toggle; "Edits… show up after the reply, so you can undo before you send the next message" | Backlinks only | Property auto-fill (manual) |
| **Tana** | **Nodes** under a system "AI chats" node; sidebar list | Started on a node with that node as context | Insert under the parent node, copy, apply supertags; command nodes write to a target with an "insert output strategy" | Internal "created by AI" flag for loop prevention | **Command nodes on events** (child added, tag added), meeting bot; loop guard < 60 s |
| **Notion AI** | Separate chat history (search, pin) | Current page / selected blocks | Inline accept/discard; AI blocks; **Agent edits pages directly**; "suggest edits" = approve each; page version history | "Who made each change"; AI label not confirmed | **Custom Agents**: schedules, DB/comment triggers, Slack; activity log |
| **Craft** | Separate session list; history 30 days | Current doc | **Explore** (propose → approve) vs **Execute** (live); **⌘Z undoes the whole last assistant action** | None | Background sessions only |
| **Mem** | Separate chat list | Open note as chip | Agent edits the note "in real time" (no accept); version-history diff; "Clean Up" previews | None | Proactive routines/reminders |
| **Heptabase** | Per whiteboard | Whiteboard | Only by drag / "New card" from chat; external MCP/CLI edits | None | None |
| **Reflect** | Not documented (ephemeral?) | Search results | AI palette on selection; external MCP edits; note history | None | None |

Sources:
- Capacities: https://docs.capacities.io/reference/ai-assistant (verified).
- Tana: https://outliner.tana.inc/learn/features/ai-chat, https://outliner.tana.inc/learn/features/command-nodes,
  https://outliner.tana.inc/learn/features/ai-command-nodes.
- Notion: https://www.notion.com/help/notion-agent, https://www.notion.com/releases/2026-08-28 (verified),
  https://www.notion.com/help/custom-agents, https://www.notion.com/releases/2026-02-24.
- Craft: https://support.craft.do/en/ai-assistant/editing (verified), https://support.craft.do/en/ai-assistant/using.
- Mem: https://help.mem.ai/features/chat, https://help.mem.ai/features/chat-limits, https://help.mem.ai/features/clean-up.
- Heptabase: https://wiki.heptabase.com/work-with-ai. Reflect: https://reflect.academy/artificial-intelligence, https://reflect.academy/note-history.

Patterns:
- **Chat as a first-class object** (Capacities, Tana) gets search and backlinks for free. Notion, Craft and Mem keep
  chats outside the document graph.
- **Review is per proposed edit** (Capacities, Notion suggest-edits) or **per turn** (Craft ⌘Z, Capacities "undo
  before next message", Zed checkpoints). No notes app reviews per word.
- **No notes app marks AI text in the body after it is accepted.**
- **Triggered runs** exist where the data model has events: Tana command nodes, Notion Custom Agents. Tana needed a
  loop guard because AI-created nodes trigger events.

---

## 5. Comments and review marks in markdown files

### 5.1 Conventions that survive as plain text

- **CriticMarkup** (`~/ref/CriticMarkup-toolkit` @ ba9011b, Apache-2.0, `README.md:221-233`):
  - Syntax: addition `{++ ++}`, deletion `{-- --}`, substitution `{~~ old ~> new ~~}`, comment `{>> <<}`, highlight
    `{== ==}{>> <<}` (`README.md:35-36,148-173`).
  - Comments are "for metadata… a note, time stamp, author initial" and render as a `<span>`, so "all newlines
    will be stripped" (`:150-160`).
  - Caveats: "Newlines should be avoided as much as possible within CriticMarkup tags". You must wrap markdown
    tags completely: `*italic {~~fonts*~>…~~}` breaks the processor (`:203-217`).
- **Who supports CriticMarkup:**
  - MultiMarkdown 6 can leave the markup, accept all (`-a`) or reject all
    (https://fletcher.github.io/MultiMarkdown-6/syntax/critic.html).
  - Marked 2 shows three tabs: markup, original, edited (https://markedapp.com/help/CriticMarkup).
  - Pandoc only via the third-party `pancritic` (https://pandoc.org/extras.html).
  - Zettlr: open requests (https://github.com/Zettlr/Zettlr/issues/35).
  - Typora: a community plugin (https://github.com/AlexShyXie/typora-criticmarkup-review), and the native request
    is still open (https://github.com/typora/typora-issues/issues/6546).
  - Obsidian: Fevol's plugin (below) and Inkling (https://github.com/AndrewBroz/obsidian-inkling).
  - CM6: `lang-criticmarkup` Lezer grammar (https://github.com/nathanlesage/lang-criticmarkup).
- **Fevol's Obsidian CriticMarkup plugin** (`~/ref/obsidian-criticmarkup` @ ffe0df4, MIT) is the most complete
  in-file review system:
  - Features: suggestion mode turns your edits into markup, gutter comments, a vault-wide suggestion index, and
    accept/reject by line, selection or document (`README.md:37-95`).
  - **Metadata:** it extends the syntax as `{++{"author":"Fevol","time":1708879304}@@text++}`. JSON is inserted
    after the opening bracket (`src/editor/base/edit-util/range-create.ts:36-38`; example in
    `src/editor/uix/extensions/range-correcter.ts:11-13`). Fields are author, date, completed, urgency and style
    (`src/editor/base/ranges/definitions.ts:7`).
  - **Threads:** replies are adjacent `{>>…<<}{>>…<<}` comments (`ranges/base_range.ts:27,67-79,97-108`).
  - Warnings: "you should not use this plugin in your main vault. There is a non-zero risk of text being removed
    when using e.g. the suggestion mode" (`README.md:12-13`). "Add comments to selection" in comment mode is still
    unchecked (`:92-95`).
- **Obsidian `%% %%`:** inline or block comments, "only visible in Editing view". They are Obsidian-specific, and the
  docs say "To hide text in other apps, use an HTML comment". An unclosed block comment hides the rest of the note
  in Reading view (`~/ref/obsidian-help/en/Editing and formatting/Basic formatting syntax.md:497-523` @ 08ef563).
- **HTML comments `<!-- -->`** are CommonMark raw HTML (block type 2 and inline) and are hidden in most renderers
  (https://spec.commonmark.org/0.31.2/#html-blocks). Smart Composer even uses `<!-- ... existing content ... -->`
  as an edit elision marker (§1.5).
- **End-of-file annotation block:** iA's Markdown Annotations (§2.1).

### 5.2 In the file or in a sidecar?

| | In-file (CriticMarkup / `%%` / `<!-- -->`) | Sidecar (thread store, edit log) |
|---|---|---|
| Portability | Travels with the file, rendered by MMD/Marked; other apps show raw braces | pile-only unless exported |
| Byte fidelity (pile I1) | **Changes the user's document**, and every comment is an edit | File untouched |
| Anchoring | Free: the marker *is* the anchor and moves with the text | Must be mapped through changes, or re-found |
| Noise | Upwelling/Patchwork: strikethrough clutter; CriticMarkup bans newlines and partial markdown spans | None |
| Agents | Agents can read the comments in the file, which helps an external agent | The agent sees them only if pile sends them |
| Risk | Fevol's data-loss warning; unclosed `%%` hides the note | Orphans after outside edits |

**Anchoring off-file, the known technique:**
- The W3C Web Annotation model pairs a `TextPositionSelector` (offsets) with a `TextQuoteSelector` (`exact`, plus
  `prefix`/`suffix` for disambiguation) (https://www.w3.org/TR/annotation-model/#text-quote-selector).
- Hypothesis's fuzzy anchoring searches near the stored position first, then by quote with context
  (https://web.hypothes.is/blog/fuzzy-anchoring). Annotations whose text is gone become **orphans**.
- The trade-off: an open issue shows the fuzzy fallback silently re-anchoring to a look-alike sentence in another
  paragraph (https://github.com/hypothesis/client/issues/7571). A former maintainer replied that requiring exact
  context would lose valid matches: "there is a trade-off between precision and recall".
- `[INFERENCE]` pile sidesteps most of this because it sees every change:
  - A comment anchored to a byte range is mapped through each `ChangeSet`, exactly as CM6 maps positions
    (PLAN-editor D3/D5). Copilot's `replaceGuard` does the same with `mapPos`.
  - Fuzzy quote matching is needed only when the file changed outside pile, which the log records as `ext`.

## 6. Cross-cutting answers to the thread questions

| Question | Evidence |
|---|---|
| Where writes appear | **In the file:** Mem, Notion Agent, Craft Execute, Claudian, Agent Client, Copilot Agent Mode. **Proposal:** Capacities, Craft Explore, Notion "suggest edits", Copilot/Smart Composer ApplyView, Zed review. **Isolated copy:** Delta worktrees (`delta.md` §3), Zed worktrees, Patchwork bot branches. Proposals pair with per-edit approval; direct writes pair with whole-turn undo (Craft ⌘Z, Zed checkpoint, Claudian rewind) |
| How people review | Line hunks + word emphasis (Copilot, Agent Client) or plain line blocks (Smart Composer, Claudian). Unit: hunk (Zed, Copilot, Smart Composer), proposed edit (Capacities, Notion), turn (Craft, Zed checkpoints), titled group (Upwelling, Patchwork). Delta: per-file Seen + "Last Turn" base |
| Anchoring | Delta: "to exact text" in transcript/file/diff, delivered with the next send. Obsidian plugins: **line numbers** (break after edits). Copilot's guard maps positions through changes |
| Interleaving, undo | Craft: one ⌘Z = whole last action. Capacities: undo until next message. Claudian: rewind overwrites outside edits (warned). Smart Composer/Copilot whole-file writes lose or merge concurrent typing `[INFERENCE]` |
| Attribution | In text: iA (file), Lex (app). In history: Google Docs, Notion, Patchwork. Agent plugins: none |
| Persistence, finding | Vault markdown (Copilot); hidden JSON (Smart Composer, Agent Client, Claudian); graph objects (Capacities, Tana); separate list (Notion, Craft, Mem). Search mostly title-only; Capacities full-text to the message |
| Triggered runs | Tana command nodes on events (loop guard); Notion Custom Agents (schedule, DB/comment, Slack; activity log); Mem routines; Craft background sessions with a completion dot |

---

## 7. Implications for pile

### 7.1 The threads view

- **A thread is a document, opened like a page.** It holds the transcript, then the **Changes** of the thread, then
  the composer. Keep the current Ask side panel as the compact form `[INFERENCE: matches Sahil's decision]`.
- **Store threads as app-private JSONL, as now** (`.pile/threads/<ulid>.jsonl`, PLAN-v0-ask §5). Don't follow
  Copilot's vault-markdown chats: they pollute `~/Pile` and get indexed and synced like notes.
- **Make threads findable like objects** (Capacities):
  - Full-text search over messages, not just titles; Copilot's title-only search is the anti-example.
  - A "threads that touched this page" list, derived from the edit log's `agent` records.
  - "Copy thread as markdown" for export.
- **Revert per turn is the primary undo for a thread** (Craft ⌘Z, Zed Restore Checkpoint). Each turn's changes are
  one undo group per file in pile's history, and one "Revert this turn" action in the thread. Claudian's rewind
  shows the trap: reverting must *invert the turn's own ChangeSets* (mapped through later edits), never restore a
  snapshot that overwrites the user's later typing.

### 7.2 Where agent writes land, and how they enter the editor

- **Every agent write becomes a pile transaction with `src: agent`, `thread`, `turn`** in the edit log. `agent` is
  already planned (`PLAN-v0-edit-log.md:85`); add the thread and turn ids.
- **pile's own agent:** give it edit tools (`replace(path, old, new)` / `apply_patch`) that pile executes as
  ChangeSets. Never a whole-file `write`, which Smart Composer and Copilot show produces whole-file rewrites and
  untouched-byte churn. Re-check the target text before applying, as Copilot's `replaceGuard` does.
- **External ACP agents:**
  - Advertise `fs.readTextFile` and serve unsaved buffers.
  - Advertise `fs.writeTextFile` and implement it as **diff(old buffer, new content) → minimal ChangeSet**,
    applied as a transaction. Copilot's `adapter.write` and Claudian's `fs.writeFile` are the anti-pattern.
  - Because Claude Code's adapter does not route Edit/Write through the client (§1.6), pile **also** needs the
    fallback for agents that write disk themselves. The writer sees an `ext` change while a thread is running,
    attributes it to that thread (the ACP tool call's `locations` and `diff` say which), and logs it as `agent`.
  - Writes that pile can't attribute stay `ext`.
- **Proposal vs direct, per thread** (Craft's Explore/Execute, Capacities' Auto-approve):
  - In *propose* mode, agent ChangeSets go to the thread's pending layer and appear only in the Changes diff.
  - In *apply* mode, they hit the page live but are still reviewable afterwards.
  - Both share one diff UI. `[INFERENCE]` Default to apply-with-review for pile's own agent, since revert is cheap.
    Default external agents to propose until a worktree/workspace story exists (`delta-local.md`).

### 7.3 The diff

- **The unit is the thread, and the base is selectable:** since thread start, last turn (Delta's "Last Turn"), or a
  specific turn. Compute it from the edit log: replay the thread's `agent` ops, or diff the state before the first
  op against now restricted to agent-attributed spans `[INFERENCE]`.
- **Granularity:** paragraph blocks, with word-level emphasis inside changed paragraphs. Use `similar`
  `diff_unicode_words` and merge adjacent changed tokens. Add a per-hunk toggle to see the sentence view
  (Scrivener's "By Clause"). Never show character-level diffs to a writer (probe §3.4).
- **Display, following Upwelling/Patchwork:**
  - Insertions get a tint.
  - Deletions collapse to a mark with the old text on hover, or "before → after" in the margin, instead of long
    strikethrough runs.
  - Show word counts per hunk ("+42 words, −17"), not lines or characters.
  - Add a minibar of where the changes are in the page.
  - Detect moved paragraphs (§3.3) and show "moved" rather than delete+insert.
- **Actions:**
  - Keep/Revert per hunk (Zed, Copilot, Smart Composer).
  - Revert the whole turn.
  - Keep all.
  - Per-file Seen (Delta).
  - Revert of a hunk = the inverse ChangeSet, logged as `src: undo` with the thread id. The rejection is recorded
    and fed back to the agent on the next send, as Copilot's tools return accepted/rejected.
- **Summary on top:** an agent-written, one-paragraph summary of the turn's changes. Patchwork found AI summaries
  "more successful than any of our other diff visualizations".

### 7.4 The comment queue (Delta's model)

- Select in transcript, diff or page and **start typing**: that creates a draft comment anchored to the selection.
  Drafts collect in a "pending" tray in the thread, each with its quote, and **⌘↩ sends them all as one user turn**
  (`delta.md` §3).
- **On the page, typing over a selection must still edit text.** Comment mode applies in the diff and transcript by
  default, and on the page only via an explicit key (Delta has a comment-mode toggle on file tabs, `delta.md` §3).
  pile's page invariant is that typing edits.
- **Serialise comments to the agent** as quote + location (path, byte range, edit-log seq) + comment text, like
  Claudian's `<editor_selection path lines>`. Add the surrounding paragraph so external agents can find it without
  pile's anchors.
- **Agent replies link back to the comment** (Delta). Patchwork's "bot leaves comments with edit rationale" suggests
  the agent can also attach a one-line *why* to each hunk.

### 7.5 Anchoring that survives edits

- **Store** each anchor as `{doc id, edit-log seq, byte range, quote, prefix/suffix ~32 bytes}`. The fields are W3C
  position+quote selectors plus the log sequence (PLAN-v0-ask §5 already stores the seq on quotes).
- **Map** anchors through every ChangeSet while pile is running (exact, no heuristics).
- **On `ext` changes or after reopening,** first map through the logged `ext` ops, which pile already folds in as a
  diff. Only if that fails, re-find by quote near the old position.
- **If the quote is gone or ambiguous, mark the comment orphaned** and show it with its quote. Never silently
  reattach, which is Hypothesis's failure in issue 7571.
- **Diff anchors** (comments on a hunk) are anchored to the *new* side's range plus the hunk's turn id, so they
  stay attached after keep/revert.

### 7.6 Attribution in a byte-faithful markdown editor

- **Authorship is a projection of the edit log, never bytes in the file.**
  - Replay ops and keep a span map (a range set, mapped like decorations) of `{human | agent:<thread>/<turn> |
    paste | ext}`.
  - A human edit inside an agent span splits it, which is iA's "as you type over AI text you can see it becoming
    your own" (https://ia.net/topics/ia-writer-7).
- **Show it as a view toggle,** like iA's ⇧⌘A and Upwelling's "Show Changes": a quiet tint for agent text, a
  per-page "N words by agent" count (iA shows counts per author), and click-through to the thread and turn.
- **Optional export, not default storage:** "Export with authorship" could write an iA-compatible annotation block
  for interop. Design pile's own format if it ever stores one in-file: iA asks not to clone, and its ranges are
  grapheme indexes.
- **Paste from an agent's transcript into the page** (Ask's copy flow) is attributed `paste` with a provenance
  pointer to the thread message. That is the equivalent of iA's "Paste as AI" without a dialog `[INFERENCE]`.

### 7.7 Triggered and background runs

- A background or triggered run is still a thread, with its own Changes. It should land in **propose** mode by
  default and surface as an inbox item or dot (Craft's completion dot, Delta's Inbox).
- Agent writes must not trigger further agent runs: Tana needed a < 60 s loop guard for AI-created nodes. Key
  triggers on `src != agent`.
- Keep an activity log per run (Notion Custom Agents). For pile this is the thread itself plus the edit log.

### 7.8 What to avoid

- Whole-file rewrites by a second "apply" model (Smart Composer) or `vault.modify`/`adapter.write` of full
  content (Copilot). Both break I1 and undo.
- Diffs that are display-only after the fact, with no revert (Claudian, Agent Client), and naive `- old`/`+ new`
  rendering (Copilot Agent Mode).
- Line-number anchors for selections (Copilot, Smart Composer, Agent Client), and reading selection text from disk
  instead of the buffer (Agent Client).
- Snapshot rewind that overwrites the user's later edits (Claudian's warning).
- Review comments or suggestions written into the markdown as CriticMarkup/`%%`/HTML comments by default: they
  change the user's bytes, CriticMarkup can't span newlines, and its metadata extension embeds JSON.
- Per-character suggestions (Google Docs and Word clutter, per Upwelling) and character-level diffs.
- Title-only thread search. Threads stored as vault notes.
- Fuzzy re-anchoring without an orphan state.

### 7.9 Licences for borrowing

- **Code OK:** `similar`, `imara-diff`, `dissimilar`, Agent Client, CriticMarkup toolkit (Apache-2.0); Claudian, Smart Composer, Fevol's plugin (MIT).
- **Ideas only:** Copilot (**AGPL-3.0**), Zed (GPL). **Formats:** iA Annotations is open but iA asks not to clone it (`README.md:26-28`); CriticMarkup is open.

## 8. Sources at commits

| Repo | Commit (date) | Licence |
|---|---|---|
| `~/ref/claudian` (YishenTu/claudian) | db3ebf3 (2026-10-12) | MIT |
| `~/ref/obsidian-copilot` (logancyang) | 8da57fb (2026-10-11) | AGPL-3.0 |
| `~/ref/obsidian-agent-client` (RAIT-09) | 3d069c9 (2026-09-14) | Apache-2.0 |
| `~/ref/obsidian-smart-composer` (glowingjade) | 6b38ab3 (2026-01-27) | MIT |
| `~/ref/claude-code-acp` (zed-industries) | fe8b69e (2026-10-12) | (not checked) |
| `~/ref/similar` (mitsuhiko) | 96993d9 (2026-09-28), v3.2.0 | Apache-2.0 |
| `~/ref/imara-diff` (pascalkuthe) | f02e46a (2026-06-21), v0.2.0 | Apache-2.0 |
| `~/ref/dissimilar` (dtolnay) | cab43ff (2026-08-07), v1.0.11 | Apache-2.0 (+MIT parts) |
| `~/ref/Markdown-Annotations` (iainc) | f67628f (2025-11-05), spec v0.2 | none in repo |
| `~/ref/CriticMarkup-toolkit` | ba9011b (2021-02-27) | Apache-2.0 |
| `~/ref/obsidian-criticmarkup` (Fevol) | ffe0df4 (2026-08-07) | MIT |
| `~/ref/obsidian-help` | 08ef563 | (docs) |

Sections 1.2–1.5 were read by sub-agents; I re-verified the load-bearing lines (Agent Client fs stubs, Copilot `VaultClient.writeTextFile`
and `renderDiff`, both `vault.modify` commits, Claudian OpenCode `fs.writeFile`). Line numbers prefixed `~` are approximate.
