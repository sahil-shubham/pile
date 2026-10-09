# pile roadmap: a keyboard-first pad with an agent you talk to, not one that types over you

Status: **direction proposed, rev 3 (2026-10-08)**, fresh repo (`pile-reimagined`, no commits). This is the map
the other plans hang off; the research behind each decision is in `docs/research/`. Supersedes
`../pile.quest/PLAN.md` (Electrobun + Hermes), whose lessons are in `docs/research/old-pile-and-openrouter.md` §1.

- Rev 2: UI on gpui-base; own agent loop (zeroclaw evaluated); any OpenAI-compatible endpoint; selection-first
  agent entry.
- Rev 3:
  - The editor follows **Typora**: source-first live preview with inline images, LaTeX and code, ⌘/ source
    toggle. It isn't markdown-only, and `zorite-editor` is the markdown engine.
  - The **bar is a launcher and a capture editor**, with capture from anywhere and **no macOS permission unless
    you invoke "capture selection"**.
  - The format spec comes from your real notes: Obsidian Second-Brain (1,322 files) and the Typora-era notes.
  - Sputlit/Mexit are a reference for feel, not a spec.

| Plan | Covers |
|---|---|
| `PLAN-shell-and-editor.md` | M0 skeleton, spikes, budgets; M1 the pad: editor surfaces, files/vaults, bar + capture pad, capture tiers, keymap |
| `PLAN-providers-and-privacy.md` | M2: endpoint profiles (OpenRouter + any OpenAI-compatible), ZDR invariant, onboarding |
| `PLAN-agent-and-threads.md` | M3 engine, threads, tools, permissions; M4 proposals, review, comments |
| `PLAN-skills-and-reminders.md` | M5 skills + `AGENTS.md`; M6 reminders, routines, resident mode |

## The story

1. **⌥Space** anywhere: the bar is there in under 30 ms. Type to jump to a note, thread or command. Or just start
   writing: ⇧↩ turns the bar into a small editor, ⌘↩ files it into your Inbox (or today's daily note) and the bar
   is gone.
2. **Capture without ceremony.** Select text in Safari and pick *Capture to Pile* from the right-click menu (or your
   Services shortcut), or copy something and summon the bar, which offers the clipboard, or click the browser
   extension. The capture pad opens with the quote and its source; add a line of your own; ⌘↩. No permission prompt
   for any of this. Only the optional "capture selection" hotkey asks for Accessibility, the first time you use it.
3. **Writing feels like Typora.** Markdown renders as you type; markers reappear only on the line you're on; images,
   `$\LaTeX$` and highlighted code sit inline; ⌘/ shows the raw source. F8 focus, F9 typewriter. Your Obsidian vault
   and Typora folders open as they are: wiki links, `![[Pasted image …]]`, `./assets/…`, tasks, tags, all resolved.
   Scratch can be any language, like paperoll: a JSON blob or a Python snippet is just a file with a highlighter.
4. **Select a chunk of text, then talk about it.** ⌘L asks, verbs explain/summarize/continue, ⌘⇧M comments. The
   answer arrives in a thread beside the note. The agent **never types into your note**: it proposes, you accept
   hunks with `y`, accepted hunks are in your undo stack.
5. Threads are cheap and many; ⌘T jumps, Ctrl-Tab flips back; each file lists the threads about it.
6. **`/remind call the bank thu`** becomes a reminder at Thu 09:00 without a model. Routines land unread threads in
   an Inbox.
7. **Skills** are `SKILL.md` folders; `AGENTS.md` is the only memory.
8. **Your model, your terms**: OpenRouter pinned to zero-data-retention endpoints, or any OpenAI-compatible endpoint
   (Ollama on localhost: nothing leaves the machine). No account, no telemetry.

## First principles

1. **One writer per user file, and it's the editor.** Agent proposes, editor applies (`old-pile-and-openrouter.md`
   §1.6). Captures are user actions, so they go through the same write path.
2. **Files are the database, and other tools' files are respected.** Open any folder; never rewrite bytes you didn't
   edit; never write metadata into notes; honour Obsidian/Typora attachment conventions.
3. **One process, one binary.** Rust + GPUI; the agent loop does no IO of its own.
4. **Privacy is a request invariant per endpoint**, pinned by a test.
5. **Permissions are earned at the moment of use.** pile works fully with none. Automation and Accessibility are
   requested only by the features that need them, after pile explains what they read.
6. **No shell tool, so no sandbox.**
7. **The bar and the editor are the product**; every action is a rebindable `Action` listed in the bar.
8. **Budgets are CI gates.**

## Where we are (2026-10-08)

- Repo empty. Research in `docs/research/`:
  - **Your notes** (`notes-corpus.md`):
    - Second-Brain is an Obsidian vault with vim mode on, 2,696 wiki links, 2,366 tasks, 1,146 tags, 1,230 remote
      images and 54 `![[Pasted image]]` embeds from `Assets/`, and Obsidian's reminder plugin.
    - The Typora notes add inline LaTeX, `./assets/` images with `<img height>`, and `<sub>/<sup>`.
    - p99 note size is 22 KB.
  - **zorite-editor** (`zorite-editor.md`): MIT, pure GPUI, Typora-style reveal-on-caret. It renders nearly all of
    the above. Gaps: `<img>`/`<sub>`/`<sup>`, focus dim, multi-cursor. Bus factor 1. Locked to gpui-pre 0.3.2 vs our
    0.3.8 (spike).
  - **Capture** (`quick-capture.md`):
    - Permission-free paths: Services (works in Safari and Chrome), the `pile://` scheme, a browser extension with
      native messaging, and the clipboard row.
    - Automation gives a browser's URL/title; Accessibility gives any app's selection.
    - GPUI lacks Services, rich pasteboard types and text drops, so we add them via objc2.
  - **gpui-base**, **awesome-gpui**, **agent engines**, **Delta**, **fx**, **OpenRouter**, **old pile**, **Sputlit/Mexit**:
    as summarised in rev 2 (see each file).

## Decisions taken

| Decision | Choice | Why |
|---|---|---|
| UI stack | `gpui-kit = { version = "=0.7.1", default-features = false }` (gpui-base only) + pile-owned widgets | Control of feel; no component look |
| Editor | **Typora model.** Markdown: `zorite-editor` behind a pile wrapper. Other text: gpui-base `Editor`. One tree-sitter highlighter feeds both | zorite already does reveal-on-caret + images/math/code/tables/wiki links; building that on base is months |
| File model | Any UTF-8 text file + language id; any folder is a vault (Obsidian/Typora conventions honoured) | Your corpus; paperoll's not-just-markdown |
| Command bar | Launcher + **capture pad** (the markdown surface inside the bar), summoned over any app | Quick capture is half the point |
| Capture | Tier 0 (no permission): Services, clipboard row, paste/drop, `pile://`. Tier 1: browser extension. Tier 2: Automation per browser, on click. Tier 3: Accessibility, only for "capture selection" | pile usable with no permissions |
| Agent engine | Own sans-IO state machine + thin SSE client; rig-core fallback | Host-owned tools, privacy invariant |
| Endpoints | OpenRouter (ZDR enforced) + any OpenAI-compatible base URL, in M2 | Open source, local option |
| Writes to user files | Only the editor/save path; agent sends proposals | Principle 1 |
| Storage | Plain files; threads JSONL; no SQLite in v0 | Grep-able |
| Tools in v0 | Scoped read/list/search, propose edit/create, threads, skills, reminders, ask_user | Small surface |
| Platform | macOS arm64 first, then Linux | Capture/notifications are per-OS |
| License | Apache-2.0 intended, after the S6 dependency audit | Possible GPL crates in GPUI's tree |

## Architecture

```mermaid
flowchart LR
  subgraph app["pile (one process)"]
    APP["pile-app<br/>windows · views · actions · keymap"]
    UI["pile-ui<br/>bar + capture pad · MarkdownSurface (zorite-editor) · CodeSurface (base Editor) · highlighter"]
    MAC["pile-macos (objc2)<br/>Services · pasteboard · panel · AX/Automation (on demand)"]
    AG["pile-agent (no GPUI, no IO)<br/>Run state machine · tools · request builder"]
    IO["AgentIo<br/>small tokio runtime · reqwest · SSE"]
    CORE["pile-core<br/>file model · vault conventions · threads · reminders · skills"]
    APP --> UI
    APP --> MAC
    APP <--> AG
    AG -- "CallModel" --> IO
    IO -- "deltas" --> APP
    APP --> CORE
  end
  EXT["browser extension"] -- "native messaging → pile --native-host" --> APP
  OSX["Services menu · pile:// · clipboard"] --> MAC
  CORE <--> FS[("any folder: notes · assets · threads · skills")]
  IO --> OR["openrouter.ai (zdr)"]
  IO --> LOCAL["Ollama / any OpenAI-compatible"]
```

## Milestones and deliverables

| # | Deliverable | Done means | Plan |
|---|---|---|---|
| **M0** | Skeleton, spikes, budgets | Signed dev `.app`; S1–S8 answered (zorite on gpui-pre 0.3.8 + corpus round-trip, notifications, resident/hotkey, http, open-with + scheme, license audit, bar, Services); budgets in CI | shell-and-editor §1–3 |
| **M1** | The pad + capture | Your vault opens faithfully and round-trips byte-identical; Typora-style editing with ⌘/ toggle, images, math, code; code files editable; bar with capture pad; Tier 0 capture (Services, clipboard, paste/drop, `pile://`); single instance, open-with | shell-and-editor §4 |
| **M2** | Endpoints + privacy | OpenRouter OAuth/paste + any OpenAI-compatible endpoint; ZDR catalog + local probe; privacy test green | providers-and-privacy |
| **M3** | Threads | Select → ask/verbs → thread; read-only tools; thread store, switcher, cancel/steer, revert; permissions | agent-and-threads §1–7 |
| **M4** | Proposals + review | Agent changes files only via proposals; hunk review; comments | agent-and-threads §8 |
| **M5** | Skills | Discovery + trust prompt, `/skill`, built-in verbs, agent-authored skills, `AGENTS.md` | skills-and-reminders §M5 |
| **M6** | Reminders + resident + more capture | Reminders, notifications, tray, login item, ⌥Space from background; Tier 1 browser extension; Tier 2/3 capture on demand; routines | skills-and-reminders §M6, shell-and-editor §4.6 |
| **M7** | Open-source release | License, notarized `.app`, Homebrew cask, privacy doc, CI, Linux build | below |

```mermaid
flowchart LR
  M0 --> M1
  M0 --> M2
  M1 --> M3
  M2 --> M3
  M3 --> M4
  M4 --> M5
  M1 --> M6
  M3 --> M6
  M5 --> M7
  M6 --> M7
```

Inside M1, the order is: S1's editor wrapper, then vault conventions + round-trip, then the bar, then the capture
pad, then Services. Use it daily from M1 and reorder by what hurts.

## M7: open-source release

- License: Apache-2.0 intended, confirmed after S6. MIT notices kept for zorite crates. No code from GPL projects.
- `cargo-packager` `.app`/`.dmg`, Developer ID + notarization, hardened runtime; entitlement
  `com.apple.security.automation.apple-events` (Tier 2); Info.plist `NSServices`, `CFBundleURLTypes`,
  `NSAppleEventsUsageDescription`. Homebrew cask. Browser extension published separately.
- README states the per-endpoint privacy promise, the permission tiers, and the remote-image setting.

## Not in this plan

- Sync, mobile, multiplayer, accounts, a pile server.
- PDF/epub readers and archiving (shown as info cards; open in default app).
- LSP, build/run, terminals: code files are edited, not developed.
- Share extensions and Safari web extensions (Xcode-only targets; Services covers Safari).
- Screenshot capture (needs Screen Recording).
- Shell tool, web fetch, MCP client, external ACP agents; embeddings.

## Open questions

1. **Vim mode.** Your Obsidian vault has `vimMode: true` and `imap jk <Esc>`. Is modal editing needed in pile, and
   by when? Neither zorite-editor nor base `Editor` has it, and Zed's vim crate is GPL. That makes it a pile-built
   layer: a real chunk of work, best after M1.
2. **Capture target default**: Inbox file, or today's daily note when the vault has a daily-note format?
3. **Inline reminders**: Obsidian's reminder plugin syntax `(@2024-04-23 06:44)` appears 12 times in your daily
   notes. Should pile read reminders written inside notes (read-only, never writing markup), or keep reminders
   only in `reminders.json`?
4. **ZDR stance**: refuse rather than downgrade when a model has no ZDR endpoint. Confirm.
5. **macOS floor**: 15+ per gpui-kit docs; verify 13/14 in M0?
6. **ACP** exposure later: `pile acp` and/or external agents.
