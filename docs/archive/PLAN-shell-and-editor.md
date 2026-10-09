# pile shell + editor: M0 skeleton and budgets, M1 the pad

Status: **Plan, rev 3 (2026-10-08).** Part of `PLAN-roadmap.md`.
- Rev 2: UI on gpui-base with pile-owned widgets.
- Rev 3:
  - The editor follows **Typora**: source-first live preview, inline images, LaTeX and code, ⌘/ source toggle. It is
    **not markdown-only** (paperoll). The engine for markdown is `zorite-editor`.
  - The bar is a launcher **and** a capture editor. Capture from anywhere works with no permissions; Accessibility
    is asked for only by the "capture selection" command.
  - Sputlit/Mexit are references for feel, not a spec.

Grounding:
- `docs/research/notes-corpus.md`: your real notes (Obsidian Second-Brain, 1,322 files; Typora-era notes).
- `docs/research/zorite-editor.md`, `docs/research/quick-capture.md`, `docs/research/gpui-base.md`,
  `docs/research/awesome-gpui.md`.

## Goal

A quiet, keyboard-first pad that opens your existing notes faithfully and becomes the default handler for `.md`
and plain text/code files. A command bar you can summon anywhere, type a note into, and capture into. Both exist
and are good before any agent does.

---

## 1. UI stack

`gpui-kit = { version = "=0.7.1", default-features = false }`. This pulls `gpui-pre =0.3.8`, the platform backend
and `gpui-base`, and no `gpui-component` (`gpui-base.md` §3). Never enable kit `tree-sitter*` features (they
re-enable component).

**Two editor surfaces over one file model** (`zorite-editor.md` §3, §6):

| Surface | Engine | For |
|---|---|---|
| `MarkdownSurface` | `zorite-editor` 0.11 (MIT, pure GPUI, no component/base dependency) behind a pile-owned wrapper | `.md`, `.markdown`, scratch notes |
| `CodeSurface` | gpui-base `Editor` + pile's tree-sitter highlighter | every other UTF-8 text file |

- Why zorite-editor:
  - It already is the Typora model: rendered inline, raw source revealed on the caret's row, whole-document raw
    mode via `clear_markdown_style`.
  - It renders images, inline/display math, code fences with a host highlighter, tables with in-cell editing,
    tasks, footnotes, `==highlight==`, `[[wiki links]]`, `#tags` and `![[embeds]]`, which is nearly your whole
    corpus (§4.3).
- Why not build live preview on base `Editor`: it has no concealment layer, inline or block widgets, or variable
  line heights. That would be months of work inside a churning crate (`zorite-editor.md` §6c).
- Risks we accept:
  - zorite-editor has one maintainer and one host app, and is 4 months old.
  - Undo is whole-document snapshots (fine at your p99 note size, 22 KB).
  - Single selection only.
  - The wrapper keeps "vendor it" a Cargo path change.
- **One highlighter, two surfaces**: tree-sitter grammars via `tree-sitter-highlight`, implementing base's
  `InputHighlighter` for `CodeSurface` and zorite's `set_code_highlighter` closure for fenced code. The grammars
  come from your corpus: python, yaml, json, go, js/ts, rust, bash, toml, html/css, plus asm and terraform if
  cheap. Each grammar costs ~0.5–1 MB.

`crates/pile-ui` (pile-owned widgets on base, roughly 5–10K lines): theme, the bar, grouped virtual list,
caret-anchored combobox, menu, kbd, icons, highlighter, thread transcript and composer (M3), overlay host. Every
third-party editor/widget type is wrapped once, so upstream breaks touch one module. Copy only from permissive
sources (hi5, Steward, Zeron, zorite crates); never from paperoll, the Zorite app, Waku or RED (GPL).

## 2. Workspace layout

```
crates/
  pile-core/      no GPUI. vault, file model, atomic writes, identity, thread store, reminders, skills, settings
  pile-agent/     no GPUI, no IO. run state machine, endpoint profiles, request builder, tools, permissions
  pile-ui/        widgets on gpui-base + the two editor surfaces + highlighter
  pile-macos/     objc2 shims GPUI lacks: Services provider, pasteboard (changeCount, all types), drag types,
                  accessory policy/panel, AX + Automation (feature-gated), SMAppService
  pile-app/       windows, views, actions, keymap
  pile/           binary: args, single-instance handoff, `--native-host` mode (§4.6)
bench/  scripts/bundle.sh  docs/
```

Release profile: `lto="fat"`, `codegen-units=1`, `panic="abort"`, `strip="symbols"`. The dev profile puts
`opt-level=3` on gpui/text crates. `test-support` is dev-only.

## 3. M0: skeleton, spikes, budgets

Deliverables:
- The workspace.
- A signed dev `.app` (`quest.pile.app`) built by `scripts/bundle.sh` and run from `~/Applications`. Services,
  URL schemes, open-with and TCC don't work from `cargo run`, and TCC grants key on a stable signing identity
  (`quick-capture.md` §2.9).
- `bench/` + `budgets.toml` in CI.
- `docs/SPIKES.md`.

| Spike | Question | Pass |
|---|---|---|
| **S1 zorite** | Does `zorite-editor 0.11` build against `gpui-pre =0.3.8` (its own lock is 0.3.2)? `cargo tree -d` shows one `gpui-pre`. Open every note in your Second-Brain + Typora notes: renders without panic, save without edit is **byte-identical**, typing on a 22 KB note stays under the keystroke budget, Japanese IME and emoji work | All green, or a small patch we can upstream |
| **S2 notifications** | `show_system_notification` from the bundle: actions + response callback; denied authorization | Round-trip |
| **S3 resident** | Accessory policy, `WindowKind::PopUp` NSPanel bar, `global-hotkey` (Carbon, no Input Monitoring) and `tray-icon` bridged into `cx.spawn` (hi5's pattern); hide on blur | Summon over any app < 30 ms |
| **S4 http** | Owned small tokio runtime + reqwest vs `gpui-pre-reqwest-client`: SSE, cancel, binary delta | Smaller passing one |
| **S5 open-with + scheme** | Finder Open With, `open -a pile x.md`, `CFBundleURLTypes` `pile://` delivered to `on_open_urls` warm **and** cold | All four routes |
| **S6 license audit** | `cargo deny` over the full lock (possible GPL `zlog`/`ztracing` in GPUI's tree) | No copyleft |
| **S7 bar** | Bar with fuzzy ranking over 5k files + 500 threads; capture pad expand/collapse | Keystroke → frame < 8 ms |
| **S8 Services** | `NSServices` in Info.plist + `NSApp.setServicesProvider` from `pile-macos`; "Capture to Pile" from Safari, Chrome, Notes, Mail with text, HTML and image; frontmost app recorded; cold-start race | Payload reaches the bar in all four |

Budgets (provisional; M0 replaces with baseline + headroom):

| Metric | Target |
|---|---|
| Stripped binary, macOS arm64 | ≤ 20 MB (zorite-editor + ratex + grammars included) |
| Launch → caret | ≤ 150 ms warm |
| Summon → bar focused (resident) | ≤ 30 ms |
| Idle CPU | ≈ 0 % |
| Keystroke → frame, 22 KB note with images and math | < 16 ms p99 |
| Idle RSS, one window | measure, then pin |
| Stream retention (M3) | < 3× streamed bytes |

## 4. M1: the pad

### 4.1 Window

Typora's calm:
- One column (~72ch), no chrome by default; tabs and a hint bar appear only when useful.
- **Focus mode** (F8) dims everything but the current block.
- **Typewriter mode** (F9) keeps the caret line vertically centred. This is host-side, via `caret_screen_bounds()`
  in our scroll container.
- Focus-dim needs an opacity input in zorite's line painter: upstream PR first, vendor if refused.
- Light/dark follow the system.

### 4.2 Files, folders, vaults

- **File model**: any UTF-8 text file plus a language id (from the extension, or detected for extensionless
  scratch files, as paperoll does). Markdown goes to `MarkdownSurface`, everything else to `CodeSurface`. Both
  are editable. Non-UTF-8 and binary files get an info card.
- **Vault**: any folder. Default `~/Pile/`, but pointing pile at an existing Obsidian or Typora folder must just
  work. pile reads `.obsidian/app.json` (attachment folder, daily-note format) when present and never writes into
  `.obsidian/`.
- **Scratch (⌘N)**: nothing is written until the first character, then `~/Pile/notes/YYYY-MM-DD-HHmm.md`. Use
  "Change language" (bar) to turn a scratch into `.json`, `.py`, … with the matching surface. That's paperoll's
  one roll of typed pages, as files.
- **Open anything**: `pile path[:line]`, Finder, drag a file, ⌘O.
- **Save**:
  - Autosave 500 ms after the last edit, on blur and on quit.
  - Atomic: temp file in the same dir, `fsync`, `rename`, `fsync` the dir. Mode, line endings and trailing
    newline are kept.
  - **Lossless**: bytes outside edited ranges are never rewritten. No normalising list markers, escaping, or
    reflowing. This is a test (§5).
- **External change**: identity is (dev, inode, size, mtime, hash), watched with `notify`. Clean buffer: reload
  silently. Dirty buffer: *Keep mine / Load theirs / Diff*.
- **Single instance** via `~/Pile/.pile/pile.sock`. Recent files are kept in `.pile/recent.json`. pile never
  writes metadata into user files.

### 4.3 The markdown surface (what must render)

Requirements come from your notes (`notes-corpus.md`), not from a feature wishlist.

| Construct | In your notes | Plan |
|---|---|---|
| Headings, emphasis, nested/loose lists, quotes, links | everywhere | zorite. CommonMark delimiter rules must degrade gracefully (Typora corpus has unbalanced `**`) |
| Tasks `- [ ]` | 2,366 in 381 files | zorite, clickable |
| `[[wiki links]]`, `#tags` | 2,696 / 1,146 | zorite renders them; pile resolves links by vault-wide name, `[[Note#Heading]]` by slug |
| `![[Pasted image ….png]]` embeds | 54 | resolve by filename in the attachment folder (`Assets/` in your vault), then vault-wide |
| `![](url)` remote images | 1,230 | async fetch + disk cache; setting "Load remote images" (on by default, like Typora/Obsidian; off means no network from opening a note) |
| `![](./assets/x.png)`, `<img src height=…>` | Typora notes | relative to the **note's directory**; raw, `./`, `../`, percent-decoded. `width`/`height`/`style="zoom"` honoured. **`<img>` isn't rendered by zorite today**: upstream PR |
| Inline `$…$`, display `$$…$$` | ~230 spans | `ratex-gpui` (MIT, KaTeX-level coverage) via zorite's math provider. Pandoc-style `$` rule. Raw TeX shown under the caret. Parse failure shows the source, never drops text. Structural math editing not used |
| `<sub>`, `<sup>`, `<br>`, `<u>`, `<mark>` | ~70 | zorite does `<u>`/`<mark>`; `<sub>`/`<sup>`/`<br>`: upstream PR. Other tags shown as source |
| Fenced code | 146 fences, 94 without language | zorite card + pile highlighter; language picker |
| `==highlight==`, footnotes, tables | 140 / 1,004 / 66 rows | zorite |
| YAML frontmatter | web clippings | folded/dimmed block (zorite has `key:: value`, not YAML: check in S1, PR if missing) |
| Mermaid | none | later, `mermaid-rs-renderer` via zorite provider |

- **⌘/ toggles source mode** for the whole document (`clear_markdown_style` / `set_markdown_style`), keeping the
  caret. In `CodeSurface` it's a no-op with a hint.
- **Paste and drop images**: write into the folder's convention. That's Obsidian's attachment folder if the vault
  has one, `./assets/` (Typora) if the note's folder has one, else `./assets/` by default. Names follow the
  convention found (`Pasted image YYYYMMDDHHMMSS.png` or `image-YYYYMMDDHHMMSSmmm.png`). The link syntax matches
  the vault: `![[…]]` in Obsidian vaults, `![](./assets/…)` otherwise.
- **Completion**:
  - `[[` lists notes, `[[Note#` its headings.
  - `#` lists tags.
  - `/` lists a small command set: code block, math block, table, task, date, remind, plus skills in M5.
  - The combobox is pile-ui, anchored with `caret_screen_bounds()`. Enter picks, Esc closes, a "Create …" row
    appears when nothing matches.
- **Selection hint strip** (agent entry, M3): after a selection settles, ⌘L ask · ⌘⇧M comment · ⌘⇧A capture to….

### 4.4 The code surface

Base `Editor`: line numbers, folding, search/replace, soft wrap off by default. Our highlighter. Editable;
"read-only" is a per-tab toggle (⌘E), not the default. Files over 5 MB open read-only without highlighting. No
LSP, no build tools: this is an editor for files you open, not an IDE.

### 4.5 The bar: launcher and capture pad

One `pile_ui::Bar`. It lives in-window (⌘K) or as a summoned panel over any app (⌥Space), same entity.

**Launcher**:
- One input; recents and actions when empty; fuzzy ranking (`nucleo-matcher` + frecency) grouped by kind.
- Scopes drill in (Files, Threads, Skills, Reminders, …) and Backspace on an empty input steps out.
- Enter is the primary action, ⌘Enter the secondary one, shown only on the active row. Tab sends the query to the
  agent as a new thread (M3).
- Sputlit's details (hover only after real pointer movement, active index reset on new results, create row near
  the top) are starting points to tune in S7, not fixed numbers.

**Capture pad** (the editor inside the bar):
- ⇧↩, or typing text that matches nothing and pressing ⌘↩, expands the bar into a compact `MarkdownSurface`
  (same engine, same rendering, ~40% screen height). You write a note right there.
- A target chip at the bottom shows where it goes: default **Inbox** (`~/Pile/inbox.md`, appended under a
  timestamp heading) or today's daily note if the vault has a daily-note format (yours: `Daily Notes/MMM DD,
  YYYY.md`). Tab on the chip retargets: any note, a new note, or a thread.
- ⌘↩ saves and hides. Esc hides and keeps the draft, so the next summon resumes it.
- Captured content arrives pre-filled: quoted text (HTML converted to markdown), the image saved as an
  attachment, and a source line with app, title and URL when known. Your cursor sits below it. The append is the
  user's action, so the editor/save path writes it, not the agent.

### 4.6 Capture from anywhere (permissions only when asked)

pile is fully usable without any macOS permission. Every mechanism below lands in the capture pad
(`quick-capture.md` §1–3).

| Tier | Mechanism | Permission | Gets |
|---|---|---|---|
| 0 | **Services**: "Capture to Pile" (text/HTML/RTF), "Capture image", "Capture files" in app menus and right-click, assignable shortcut in System Settings. Works in Safari and Chrome | none | selection, frontmost app |
| 0 | **Clipboard row**: on summon, if the pasteboard `changeCount` moved, show "Capture clipboard (text · 2 lines)". Contents are read only when chosen; concealed/transient types are ignored | none (macOS 15.4+ may show a one-time paste alert) | text, HTML, URL, image, files |
| 0 | ⌘V into the pad; drop files on the pad | none | anything pasted; files |
| 0 | `pile://capture?text=&url=&title=` + a bookmarklet in Settings | none (browser asks to open pile) | selection, URL, title |
| 1 | Browser extension (Chromium/Firefox, `activeTab` + `nativeMessaging`) talking to `pile --native-host`; manifest written only when you click "Enable browser capture" | browser's own | selection as HTML→markdown, URL, title, page |
| 2 | "Add page URL & title" chip after capturing from Safari/Chromium: AppleScript, checked with `AEDeterminePermissionToAutomateTarget` | **Automation, per browser, on first click** | URL, title |
| 3 | **"Capture selection" command** (its own hotkey): `AXSelectedText`, else snapshot pasteboard → synthetic ⌘C → wait for `changeCount` → restore every type | **Accessibility, asked the first time you run it**, with pile's own explainer first | selection from any app |

Rules:
- No event taps (Input Monitoring).
- No background clipboard reading.
- No toggling other apps' accessibility modes.
- The pasteboard layer is pile's own: GPUI's clipboard bridge drops HTML, RTF and URLs on restore.
- Trust is re-checked on each Tier 3 run; declined means the command says "Needs Accessibility" with a link,
  nothing else changes.
- **Captured content is untrusted** (`pile://` and the extension are web-reachable). It goes into the pad for you
  to keep or discard and can never trigger agent actions by itself.

### 4.7 Keymap

Editing keys follow Typora where they don't collide with pile's app keys. Defaults are in `assets/keymap.json`;
overrides go in `~/Pile/.pile/keymap.json` or the recording rebind UI (conflicts take the key and say so). The
keymap viewer is ⌘?.

| Key | Action | Context |
|---|---|---|
| ⌘K · ⌘P · ⌘T · ⌘⇧P | Bar · files · threads · commands | global |
| ⌥Space · (unset) | Summon bar · capture selection (Tier 3) | system |
| ⌘N · ⌘O · ⌘W · ⌘⇧T · Ctrl-Tab | New scratch · open · close · reopen · MRU | global |
| ⌘/ | Source mode toggle | Markdown |
| F8 · F9 | Focus mode · typewriter mode | Markdown |
| ⌘1–6 · ⌘0 | Heading level · paragraph | Markdown |
| ⌘B · ⌘I · ⌘U · ⌘⇧` · Ctrl⇧` | Bold · italic · underline · inline code · strike | Markdown |
| ⌘⇧K | Link (Typora's ⌘K is the bar here) | Markdown |
| ⌘⌥C · ⌘⌥B · ⌘⌥T | Code block · math block · table | Markdown |
| Tab / ⇧Tab | Indent / outdent list | Markdown |
| ⌘F · ⌘G · ⌘⇧G · ⌘⌥F | Find · next · prev · replace | both surfaces |
| ⌘E | Read-only toggle | Code |
| ⇧↩ · ⌘↩ · Esc | Expand to capture pad · save capture · hide (keep draft) | Bar |
| ⌘L · ⌘⇧M · ⌘⇧A | Ask · comment · capture selection to… | selection |
| ⌘J | Thread panel / focus swap | global (M3) |

### 4.8 Settings

`~/Pile/.pile/settings.json` (JSON with comments), hot-reloaded: vault path, fonts, theme, autosave, remote
images, capture target, endpoints (M2), permissions (M3). The agent can never propose edits under `.pile/`.

## 5. Testing

- **Corpus round-trip** (local, opt-in via `PILE_CORPUS=<dir>` since your vault is private; a distilled public
  fixture set lives in `tests/fixtures/`):
  - every note opens without panic;
  - save-without-edit is byte-identical;
  - a one-character edit changes only that range;
  - every local image and embed reference resolves.
- `pile-core`: atomic-write crash points, identity changes, image path resolution (relative, `./`, `../`,
  percent-encoded, spaces/non-ASCII, `![[…]]`, `typora-root-url`), attachment naming per convention.
- `pile-macos`: pasteboard snapshot/restore keeps every type; concealed types skipped; Services payload → capture
  draft.
- `pile-ui`: bar scope stack and ranking, combobox trigger rules (word start, not in code).
- `pile-app`: headless harness (hi5 pattern) for summon → type → ⌘↩ appends to Inbox; `[[` → Enter inserts a link;
  ⌘/ round-trips the caret.
- Bench against `budgets.toml`.

## 6. Risks

- **zorite-editor dependency**: bus factor 1, needs `gpui-pre` lockstep, and has gaps we need (`<img>`,
  `<sub>`/`<sup>`, focus dim, maybe YAML). Plan: upstream PRs, vendor (MIT) the day they stall.
- **Two editor engines**: shared behaviour (find, save, dirty state, proposals in M4) must sit above the
  `Surface` trait, or features will drift between markdown and code files.
- **Services shortcut flakiness** (sometimes needs the Services menu opened once after boot) and cold-start
  delivery races. S8 tests both.
- **Remote images** are a network request on note open. On by default for fidelity; the setting exists, and the
  privacy doc says so.
- **macOS 15+** floor from gpui-kit docs.
