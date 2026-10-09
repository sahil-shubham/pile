# awesome-gpui — full catalogue and deep dives

> **Corrected 2026-10-09:** velotype, writ, Gmark and Cditor are missing here; see `block-editor.md`.

Research snapshot, 2026-10-08. Sources read: https://github.com/zed-industries/awesome-gpui README (all entries) and repo source of hi5, zorite-editor, vellum, Scratchpad, Fulgur, zlyph, ropy, Steward, Loungy, Fast Forward, tty7, Zeron, Waku, RED, Base GPUI, Bezel, adabraka-ui, gpui-tea, gpui-devtools.
Claims carry their source URL or file:line; `[INFERENCE]` marks unverified guesses. Feeds `docs/PLAN-*.md`.

---

Source: https://raw.githubusercontent.com/zed-industries/awesome-gpui/main/README.md (generated from projects.json; key: 🔥≥1k★, 🟢 commit ≤30d, 🟡 31–90d, ⚪ >90d, 📦 archived). Stars/status are as printed in that README at fetch (2026-10-08). **Licenses are not shown in the README**; the license column below is filled only where I read it in a file/page this session ('n/v' = not verified).

## 1. Full catalogue

### Apps — Developer Tools
| Entry | What | ★ / status | License |
|---|---|---|---|
| Arbor | agentic coding workflows: git worktrees, terminals, diffs | 834 🟢 | MIT (Cargo.toml); gpui 0.2.2 |
| arc | fast API client | 18 🟢 | n/v |
| based | native DB client for teams & AI agents | 70 🟢 | n/v |
| Baudrun | serial terminal for network engineers | 30 🟢 | n/v |
| Codux | native AI coding terminal (desktop/mobile/headless) | 465 🟡 | n/v |
| DBDelve | multi-engine DB client | 174 🟢 | n/v |
| DBFlux | keyboard-first multi-DB client w/ MCP governance for AI agents | 440 🟢 | n/v |
| dbui | TablePlus-style DB editor | 11 🟢 | n/v |
| Delta | Zed team's multiplayer agent-coding environment (closed, website only) | N/A | n/v |
| Farcaster | multi-agent desktop app, embedded terminal + Neovim | 66 🟢 | n/v |
| FluxDB | DB client (MySQL/PG/SQLite/Redis) | 6 🟢 | n/v |
| Fulgur | fast text/code editor w/ E2E-encrypted sync, md preview | 54 🟢 | Apache-2.0 |
| GetCat | HTTP API client | 35 🟢 | n/v |
| GitComet | fast git UI | 901 🟢 | n/v |
| Hadron | swarm of AI agents in worktrees w/ merge gate | 28 🟢 | n/v |
| helix-gpui | Helix GPUI frontend | 539 ⚪ | n/v |
| Herdr GUI | GUI for herdr.dev, Crepuscularity+GPUI | 21 🟡 | n/v |
| hi5 | macOS **menu-bar** app approving GitHub PRs | 3 🟡 | MIT |
| hunk | diff viewer + Codex orchestrator | 76 🟡 | n/v |
| JayJay | keyboard-driven Jujutsu GUI | 171 🟢 | n/v |
| Kitten | API client (closed beta page) | N/A | n/v |
| lgtm | native code-review app | 103 🟡 | n/v |
| Lumi | unified cowork/code agent controller (Cursor, Claude, Codex…) | 36 ⚪ | n/v |
| mobie-studio | AI mobile test automation | 9 ⚪ | n/v |
| Navop | DB/SSH/SFTP/terminal/AI workspace | 1.8k 🔥🟢 | n/v |
| OpenMango | MongoDB workbench (macOS) | 23 🟢 | n/v |
| OxiMux | multi-agent dev cockpit (macOS) | 61 🟢 | n/v |
| pgui | Postgres GUI | 195 ⚪ | n/v |
| postman-gpui | Postman-like client | 95 🟢 | n/v |
| Rabbitty | keyboard terminal for AI CLIs across worktrees | 11 🟡 | n/v |
| RED | DB explorer w/ AI assistant that drafts queries for approval | 17 🟢 | GPL-3.0-or-later (NOTICE: links GPL zlog/ztracing from gpui tree) |
| Resolved | programmable API workspace | 4 🟢 | n/v |
| Reviu | review app for agent-written code (ACP agents, diffs, inline comments) | 85 🟢 | FSL-1.1-ALv2 |
| Runner | crew of Claude Code/Codex/Copilot/pi in real terminals | 269 🟢 | n/v |
| setu | minimal API client | 54 🟡 | n/v |
| termy | GPU terminal emulator | 441 🟢 | n/v |
| TokenMonitor | Windows token-usage tracker | 14 🟢 | n/v |
| tty7 | daemon-backed terminal, sessions survive quit, command palette ('Search Everywhere'), tray | 1.2k 🔥🟢 | Apache-2.0 |
| Vibex | local-first AI coding workbench, any ACP agent | 26 🟢 | n/v |
| Waku | native app for local coding agents (daemon + WebSocket protocol) | 1.6k 🔥🟢 | GPL-3.0-only |
| Zaku | local-first API client | 354 🟢 | n/v |
| zed | Zed editor | 91.4k 🔥🟢 | GPL/AGPL/Apache mix (gpui = Apache-2.0) |
| zedis | Redis GUI | 2.1k 🔥🟢 | n/v |
| Zeron (zeronsh/comet) | native controller for Claude Code/Codex/Cursor…, local-first w/ optional Loro sync | 3.1k 🔥🟢 | MIT |
| zlyph | minimal text editor (TUI+GPUI over shared core) | 15 ⚪ | MIT |
| zqlz | DB IDE | 192 🟡 | n/v |

### Apps — Productivity
| Entry | What | ★ / status | License |
|---|---|---|---|
| bmo | pomodoro timer | 42 ⚪ | n/v |
| coop | nostr messaging client | 201 ⚪ | n/v |
| dicto | offline MDX dictionary | 11 🟢 | n/v |
| Fast Forward | macOS window switcher (right-⌘ summon, tray-icon) | 379 ⚪ | n/v |
| gpui-todos | todo app | 74 ⚪ | n/v |
| Loungy | Spotlight/Raycast-style launcher | 1.7k 🔥📦 (archived 2026-08-25) | MIT |
| Moeka | WYSIWYG Markdown engine w/ workspaces, live diff, agent terminal (closed; website) | N/A | n/v |
| NearWord | on-screen OCR word lookup (closed) | N/A | n/v |
| nohrs | Finder alternative | 156 🟢 | n/v |
| Oxide | wasm-module browser | 36 🟢 | n/v |
| reminder (remindr) | self-hostable Notion alternative | 27 ⚪ | n/v |
| Rovar | Figma-like design editor | 57 🟢 | n/v |
| Scratchpad (the-inconvenience-store) | keyboard-first multi-doc scratchpad of code/text blocks on SQLite, macOS | 1 🟡 | n/v (Cargo: publish=false) |
| Steward | Windows launcher + QuickJS plugin platform | 11 🟢 | MIT |
| Vellum | Typora-style WYSIWYG markdown editor | 16 ⚪ | n/v |
| zex | file explorer/disk usage for Zed ecosystem | 15 🟢 | n/v |
| Zorite | Logseq-style markdown daily journal, WYSIWYG+raw, wiki links, PDFs, whiteboards | 61 🟢 | GPL-3.0-or-later (app); crates e.g. zorite-editor MIT |

### Apps — Media
Cadence (Spotify player macOS, 72 🟢), Futureboard Studio (DAW, 106 🟢), hummingbird (music player, 614 🟢), Lumia (image viewer on gpui-component, 21 🟢), Monocurl (animation env, 319 🟢), opencut (video editor, 21 🟢), Pawse (bit-perfect player, 52 🟢), rox (Foobar-style player, 77 🟢), Sonora (music streaming, 1.8k 🔥🟢), sukusho (Windows screenshot mgr, 14 ⚪), vleer (music, 214 🟢). Licenses n/v.

### Apps — System Utilities
bandmeter (Linux net monitor, 19 ⚪), clp (Wayland clipboard mgr, 10 ⚪), CLV3000-Plus (disk cleaner, 9 🟢), disktree (treemap, 2.4k 🔥🟢), omarchist (Omarchy control center, 753 🟢), OpenLogi (Logitech Options+ alt, 23k 🔥🟢), picoforge (FIDO key tool, 392 🟡), PoE2 Oracle (game overlay on D3D11, 1 🟢), ropy (clipboard manager, 193 🟢, MIT), rustat (Linux sysmon, 2 🟡), WSL2-HyperV-Firewall-Manager (27 ⚪). Others n/v.

### Demos & Examples
gpui-base64 (1 ⚪), gpui-calculator (54 ⚪), gpui-list (29 ⚪).

### Libraries
| Entry | What | ★ / status |
|---|---|---|
| adabraka-ui | 85+ shadcn-style components, own editor; needs `adabraka-gpui` fork + nightly (MIT) | 476 ⚪ |
| Base GPUI (LukeTandjung) | headless Base-UI port; git-only; MIT | 92 🟢 |
| Bezel (crabtalk) | SwiftUI-lean env-styled components; `bezel-gpui` fork; has agent skills + llms.txt | 169 🟢 |
| declarative-gpui | `ui!` macro w/ Tailwind tokens | 12 🟢 |
| Ely GPUI Component | components + wasm gallery | 574 🟢 |
| ferrum-flow | node-editor framework | 88 ⚪ |
| gpui-component | longbridge's components (now longbridge/gpui-kit) | 16.4k 🔥🟢 |
| gpui-d3rs / gpui-px / plotters-gpui | plotting | 59/59/53 ⚪ |
| gpui-flow | react-flow-like editor | 41 ⚪ |
| gpui-form | derive macro → gpui-component fields | 24 🟢 |
| gpui-hooks | React-style hooks | 17 ⚪ |
| gpui-mobile | iOS/Android layer via wgpu | 408 🟢 |
| gpui-nav | navigation | 27 ⚪ |
| gpui-pdf | page-virtualized PDF viewer (hayro) – in Zorite repo | 61 🟢 |
| gpui-router | router | 99 🟢 |
| gpui-storybook | storybook-like lib | 10 🟢 |
| gpui-symbols | SF Symbols | 17 ⚪ |
| gpui-tea | Elm-style Model/Command/Subscription runtime (Apache-2.0) | 9 🟢 |
| gpui-video-player | video | 94 🟢 |
| gpui-whiteboard | infinite whiteboard (Zorite repo) | 61 🟢 |
| GPUIX | React bindings for GPUI | 2.6k 🔥🟢 |
| guise | Mantine-inspired components | 132 🟢 |
| ratex-gpui | LaTeX renderer + structural math editor (Zorite repo) | 61 🟢 |
| rhythm-gpui | vertical-rhythm/baseline from font metrics | 10 🟡 |
| Zopra | React-style macros app framework | 24 🟢 |

### Tooling
create-gpui-app (zed-industries, scaffold, MIT, 386 ⚪); Crepuscularity (one UI codebase → GPUI/Ratatui/SwiftUI…, 44 🟢); GPUI Kit Canvas (visual designer for gpui-kit windows, 14 🟡); gpui-devtools (inspector, MIT, 16 🟢); Pulsar-Native (game engine on GPUI, 397 🟢); React Native GPUI (nucleus-os, 53 🟢).

### Resources
Duane Bester – Rust Streams (YouTube playlist); gpui-book (MatinAniss, 273 ⚪).

## 2. Deep dives

### 2.1 Text editors / note apps

**zorite-editor (packetThrower/zorite, crates/zorite-editor) — most reusable.** MIT, v0.11.1 on crates.io (https://raw.githubusercontent.com/packetThrower/zorite/main/crates/zorite-editor/Cargo.toml). Deps: only `gpui`, `unicode-segmentation`, sibling `zorite-markdown` (syntax module only) and `gpui-bidi`. Built on `EntityInputHandler` (IME), `window.text_system().shape_line/shape_text` (lib.rs ~L6171–6192), custom `Element`, auto-grows to content height. Buffer is a plain `String` (`EditorState.content`, lib.rs ~L749) with byte-range selection; **undo = whole-content snapshots** (`Snapshot{content,caret}`, `undo_stack`, UNDO_LIMIT; coalesces runs of single-grapheme inserts/deletes in `record_edit` ~L2970–2993; `splice()` ~L2484). Soft-wrap via `WrappedLine`s, with per-line wrap-row cache and **windowed-out lines** replaced by placeholder + cached row count (`ShapedDoc`, ~L6449–6480); cached per-line TextRun/display map (`CachedLineRuns`, ~L6781). Live-preview markdown (markers hidden except under caret, headings with variable line height, tables edited in-cell, lists continue on Enter, task checkboxes, alerts, fenced code via host highlighter, math/mermaid/image block providers). RTL via its own `gpui-bidi`. Spell-check squiggles fed by host. Caveats: single 7k-line lib.rs; String + snapshot undo is O(n) per undo step (fine for notes, not for MB files). README warns the app must resolve to the **same `gpui-pre` version** (`gpui = { package = "gpui-pre", version = "0.3" }`). Zorite app itself is GPL-3.0-or-later (Cargo.toml) — but the editor crate is MIT.
- Zorite root Cargo.toml: `gpui-pre 0.3`, `gpui-pre-platform 0.3` features `font-kit, wayland, x11, runtime_shaders`; `gpui-component =0.6.0` with chosen tree-sitter grammars (comment: each grammar ≈0.5–1 MB binary); `gpui-kit-assets =0.6.0` for Lucide icons (without `.with_assets` icons are empty rects); optional `gpui-fps` HUD feature (frame trace/P95/dropped frames/CPU/GPU/mem); release profile `panic=abort, codegen-units=1, lto=true, strip`; rusqlite (SQLCipher), `keyring 3` native-only, `arboard` for HTML+plain rich-text clipboard (gpui clipboard lacks HTML), `mermaid-rs-renderer` (zed-industries git), `ropey 2.0.0-beta.1` (only because gpui-component highlighter takes it). Command palette ⌘⇧P lists menu commands + shortcuts; Settings → Shortcuts page. Workspace has `os-spellcheck` (NSSpellChecker) and `os-cursors` crates.

**Vellum (wzzc-dev/vellum, 16★, ⚪).** Own `editor` crate on `gpui 0.2.2` + `gpui-component 0.5.1` + `ropey 1.6` + `tree-sitter 0.25` + `tree-sitter-md 0.5.3` (crates/editor/Cargo.toml). Architecture (crates/editor/src/lib.rs, core/document.rs): `DocumentBuffer{ source: Rope, syntax: SyntaxState, blocks: Vec<BlockProjection>, parse_version }`, `SelectionModel{anchor_byte, head_byte, preferred_column}`, `DisplayMap` + `HiddenSyntaxPolicy`, `EditCommand`/`Transaction`/`EditorController`, block signatures hashed so block ids stay stable across re-parse. UI bridges to gpui-component `InputState` for the focused block (ui/input_bridge.rs: UTF-16↔byte mapping, auto-pair, wrap-selection by typing `*`/`_`/`` ` ``). Has conflict detection, external-change watching, source/live modes, command palette, slash commands. Lesson: rope = source of truth, per-block rendering, one block is a real text input at a time.

**Scratchpad (the-inconvenience-store).** Edna-inspired: documents of typed *blocks* (code/text) stored in SQLite (rusqlite bundled), debounced autosave (≤2 s flush, also on blur/quit — README). Editing delegated to gpui-component's code editor (`gpui-component` git rev f078910…, feature `tree-sitter-languages`, `ropey =2.0.0-beta.1`), `gpui`/`gpui_platform` from zed git (`font-kit, runtime_shaders`). Inline calculators `fend-core`, `numbat-exchange-rates`; macOS `axuielement`; os-spellcheck from zorite. Strict clippy (`unwrap_used`, `todo` = deny), `unsafe_code=forbid`. `.agents/skills/gpui*/SKILL.md` + `.claude/skills` shipped (agent skills for GPUI). Perf harness described in §2.6.

**Fulgur (Apache-2.0).** Plain text/code editor on `gpui-kit 0.7.0` (features tree-sitter-languages, test-support behind a feature), `ropey =2.0.0-beta.1`, `markdown 1.0` (same crate as gpui-kit for preview), `notify 8`, rusqlite, jemalloc, keyring-core per platform, `age` E2E sync, file associations for md/txt via cargo-packager. Multi-cursor, column select, state restoration incl. unsaved content, theme JSON hot-reload (GPUI Kit theme format). Relevant as 'resident scratch editor built entirely on gpui-kit'.

**zlyph (MIT, 15★ ⚪).** `zlyph-core` shared editing engine (26 tests) with TUI + GPUI frontends, undo/redo, line/word ops; single file synced via `~/.config/zlyph/default.txt` — pattern: keep editing logic UI-independent.

**Others read only at README level:** Moeka (closed WYSIWYG engine), reminder/remindr (Notion-like), adabraka-ui's editor (README says fixed 'rope byte/char offset mismatch' bugs in v0.3.3/0.3.1 — a warning about hand-rolled rope editors).

### 2.2 Launchers / palettes / hotkey / tray / resident behaviour

**Fact base:** none of these use GPUI-native global hotkeys or tray; all use tauri-ecosystem crates.

**hi5 (jondot/hi5, MIT) — best reference for 'resident menu-bar GPUI app on macOS'.** Workspace: `hi5-core` (UI-free logic, moved unchanged from a retired Tauri shell) + `hi5-gpui`. `gpui 0.2` w/ `runtime_shaders` (lets it build with only Command Line Tools, no Xcode Metal compiler), `gpui-component 0.5`, `tray-icon 0.24`, `global-hotkey 0.8`, `notify-rust 4`, `auto-launch 0.5`, `display-info 0.5`, `objc2`, `objc2-app-kit` (Cargo.toml). Key techniques (all read):
- `platform/panel.rs` header documents exactly what gpui 0.2.2 can't do: no window position setter / per-window hide / set_level (`PlatformWindow` trait platform.rs:461-489), `Platform::hide` hides whole app, and `did_finish_launching` hardcodes `NSApplicationActivationPolicyRegular` (mac/platform.rs:1390) and overrides `LSUIElement`. Workaround: after launch call `NSApplication.setActivationPolicy(Accessory)` (`become_accessory`), adopt the NSWindow via `raw_window_handle` and call `orderOut:`/`setFrameOrigin:`/`makeKeyAndOrderFront:`. GPUI's `Display::bounds()` throws away the origin (mac/display.rs:112) so monitors come from `display-info`.
- Window options: `WindowKind::PopUp` (→ NSPanel, nonactivating), `titlebar:None`, `WindowBackgroundAppearance::Transparent`, `show:false, focus:false, is_movable:false` (main.rs `panel_window_options`). Non-activating panel never becomes key → must `cx.activate(true)` then `window.focus(&handle)` on show; hides itself on blur (`hide_on_blur`).
- Event bridging pattern: `tray-icon`/`global-hotkey` handlers are global `'static` hooks → push into `futures::channel::mpsc::unbounded` → `cx.spawn(async move |cx| while let Some(..) = rx.next().await { entity.update(..) })` (hotkey.rs, tray.rs, main.rs). Hotkey: filter `HotKeyState::Pressed` only; registration failure non-fatal; keep manager alive (`std::mem::forget`).
- Gotchas documented in tray.rs: tray-icon reports icon rect in physical px (tray-icon-0.24.2 macos/mod.rs:515) but everything else is points → read rect from `NSStatusItem.button.window.frame`; open on mouse-down and re-assert highlight on up; status item can be silently dropped near the notch (label shortened per notch runway); clicking other menu-bar items doesn't deactivate hi5 → global NSEvent monitor (`dismiss.rs`) ; display-change notifications re-clamp the panel (`screens.rs`).
- Autostart via `auto-launch` (not hand-written plists; earlier version pointed at a debug build). Keychain via `keyring 3`.
- Testing: see §2.6.

**ropy (StudentWeis/ropy, MIT, 193★).** Clipboard manager on **crates.io `gpui 0.2.2` default-features=false + `gpui-component 0.5.1`**, plus `global-hotkey 0.8`, `tray-icon 0.24`, `auto-launch 0.6`, `raw-window-handle`, `objc2` (mac), `gtk`/`x11rb` (linux), `windows-sys`, `enigo` (simulated paste), `redb` + `postcard` storage, self-update (`self-replace`), i18n, tracing. Release: `lto=fat, codegen-units=1, panic=abort, strip`. Very strict lint config (pedantic+nursery deny). Source layout: src/{app,gui,clipboard,config,repository,updater}.rs.

**Steward (iFence/steward, MIT).** Launcher + plugin platform; Windows-first. `gpui-pre =0.3.7` / `gpui-pre-platform =0.3.7` / `gpui-component =0.7.0` / `gpui-base =0.7.0` (workspace Cargo.toml comment: bump the lines together; mixing snapshots yields two incompatible gpui crates), `global-hotkey 0.8`, `tray-icon 0.24`, `nucleo 0.5` (fuzzy), `rusqlite`, `rquickjs`. docs/architecture.md decision log (read through 2026-08-19 entries): window created `show:false`, `WindowKind::PopUp`, 760×60 bar; hotkey/tray/menu events merged into one **10 ms foreground polling task** over crossbeam channel; `GlobalHotKeyManager` stored in app state (not leaked) and re-registered when the user rebinds (record keystroke via `App::intercept_keystrokes`, map GPUI `Keystroke`→`HotKey` string, persist in SQLite, rollback on failure); hide/show on Windows via native `ShowWindow` because GPUI's Windows `App::hide` is a no-op, others fall back to `App::hide/activate`; **hand-written IME-aware query input** implementing `EntityInputHandler` (composition underline, commit-at-caret; Windows needs `ImmAssociateContextEx` per frame); `gpui-component` virtualized List rendered broken on Windows → replaced with plain div stack for ≤8 rows; fuzzy ranking = nucleo score + 20·ln(1+usage). Bench (docs/benchmarks.md, Windows release): summon 14 ms first / 21 ms second, RSS 94–105 MB working set, binary 17.8 MB (thin LTO, cgu=1, abort, strip); launch-at-startup keeps hidden window alive (`CLOSE_ON_HIDE=false`) — a lazy-load GPUI-on-first-summon variant cut idle to ~2.9 MB but first summon took 0.5–4.5 s, so was reverted.

**Loungy (MatthiasGrandl, MIT, archived Aug 2026, 1.7k★).** Raycast-like; 2024-era `gpui` git (View/WindowContext API — obsolete vs. today's Entity/Window API). Useful design reading: `hotkey.rs` — `global-hotkey 0.4.2` receiver polled by `cx.spawn` loop every 50 ms; per-command hotkeys stored in BonsaiDB, `HotKey` string built from GPUI `Keystroke` (author notes GPUI doesn't report raw keycodes while Tauri hotkey uses them → 'sketchy'); fallback ⌃⌥⌘Space; `window.rs` — `WindowKind::PopUp`, `titlebar None`, centered 800×450, `observe_window_activation` → close when inactive, `cx.hide()`, state reset after 90 s hidden; `query.rs` — hand-rolled `TextView` input (String + char-index selection, own clipboard/word-select handling, `masked`), explicitly because 'GPUI is lacking a proper accessible text input'; `nucleo 0.3` fuzzy; `swift-rs` for accessibility/menu APIs; also single-instance IPC socket in main.rs (`setup_socket`, else act as CLI client). Author's own recommendation now: Project Gauntlet / Vicinae (non-GPUI).

**Fast Forward (gaauwe, 379★ ⚪).** macOS window switcher; zed git gpui; `tray-icon 0.19`, `fuzzy-matcher`, `cocoa/objc2-app-kit/core-graphics`, `macos-accessibility-client`, `mouse_position`, `prost`+`tokio-uds` (talks to a helper over UDS); triggers on right-⌘ hold (modifier-only hotkey, beyond global-hotkey's capability). Learning project, caveat in README.

**tty7 (Apache-2.0, 1.2k★).** daemon-owned PTYs so sessions survive app quit; `gpui-component` + zed git/rev (reqwest_client pinned to zed rev 1d217ee…); tray: `tray-icon 0.24` on macOS/Windows, `ksni 0.3` StatusNotifierItem on Linux (Cargo.toml comment); 'Search Everywhere' palette ⌘P (agents, past sessions, commands, SSH profiles); config.json hot-reload via `notify`; `keyring 4`; OSC-driven notifications via notify-rust on Linux/Windows and direct NSUserNotification on mac; `windows` COM AUMID stamping so Windows toasts work for unpackaged app; benchmarks vs Alacritty/Ghostty/Kitty (cold-launch memory 116 MB = GUI 105 + daemon 11).

**Takeaway for 'resident' design:** a pile-like app needs (a) tray-icon + global-hotkey, (b) accessory activation policy via objc2 after GPUI launch, (c) keep GPUI app alive with hidden/PopUp windows (Steward/hi5 keep a hidden window; Loungy/Steward resume via `activate`), (d) optional split daemon (tty7, Waku, Zeron) if reminders must fire with UI closed.

### 2.3 AI / agent chat clients

**Zeron (zeronsh/comet → app 'zeron', MIT, 3.1k★).** ARCHITECTURE.md + docs/memory-plan.md (both read):
- Engine (tokio, headless-capable) vs UI (gpui) split with typed RPC in-memory or over localhost WS; `gpui_tokio` bridges `Tokio::spawn` futures into gpui `Task`s. Single binary headed/`headless`.
- Transcript: gpui `list()` + `ListState::new(n, ListAlignment::Bottom, overdraw)`; port of 'mugen' behaviors — stick-to-bottom spring, interrupt only on user input, re-engage within 70 px, **block-granularity rows** (id `msgId#blockId`), height memoization keyed `(row id, content length, width)`, scroll-anchor absorption.
- Markdown: `pulldown-cmark` parse on `background_spawn` with coalescing (Zed pattern) + **append-incremental reparse from last stable block boundary** (crates/markdown: 'block-level markdown model + append-incremental reparse', UI-free); code blocks no-wrap so height = lines×line-height independent of highlight; syntax highlighting time-sliced in background as paint-only runs; streaming fade-in via `with_animation` opacity (paint only).
- `zeron-text` crate: pretext-style `prepare`/`layout` split using rustybuzz + ICU4X UAX#14, tested against CoreText line breaks (100% of 48k cases) so row heights are computed analytically without the text engine — valuable if pile needs fast virtualized-thread heights.
- Composer: `ComposerInput` is a **hand-rolled multiline input adapted from gpui `examples/input.rs`** (crates/ui/src/composer.rs L1–8, L1918, `impl EntityInputHandler` L4565) — compact↔expanded flip, auto-grow 76–260 px, Enter/Shift+Enter, Send→Steer→Stop morph, per-chat drafts, question wizard replacing composer. Same widget reused with key_context "PaletteSearch" for palette filters.
- Memory facts (memory-plan.md): streaming a 1.6 MB-text chat cost +18.6 MB RSS (≈11.6× raw), nothing released; fixes = doc LRU (12 docs/80 MB), delta watch frames (257 MB → 2.3 MB for a 1.6 MB reply), image LRU with `remove_asset` (one screenshot ≈48 MB decoded; atlas tiles leak until window close without a gpui patch), bounded channels, in-place fold. **Allocator lesson:** `mimalloc 0.1` drifted to bundled mimalloc v3.3.2, which retained churn as permanent RSS (908 MB for 7.3 MB docs); pinned to `v2` feature and only on macOS; Linux system malloc + periodic `malloc_trim`. Cold-open from SQLite snapshot 18 ms small / 62 ms large (debug).
- GPUI consumption: private fork `zeronsh/zui` rev 0966d06 (extracted from wingleeio/zed e2ddcc6) adding blur passes, edge-fade primitive, line-wrap closing-punctuation fix, GPU-memory bounds, `ImageSource::evict`; comment says it 'removes GPL tracing crates'. **Consumes `gpui-base` directly**: `gpui-base = { git = "https://github.com/zeronsh/gpui-component", rev = "4764fd0…" }`. Own `zeron-theme`, `zeron-markdown`, `zeron-ui` (no Zed GPL crates `markdown/ui/theme/editor` — ARCHITECTURE §4). `loro` CRDT for session docs (not needed for pile).
- Bezel (crabtalk, 169★) lists Zeron/comet as the origin of its initial components and ships its own gpui fork (`bezel-gpui 0.3`); includes 'thinking orbs' and agent skills (`skills/bezel/SKILL.md`) + llms.txt docs.

**Waku (egoist, GPL-3.0-only, 1.6k★).** Drives external agent CLIs (Claude Code, Codex, Cursor, Pi, Amp…) via native structured protocols; architecture: desktop = RPC client of `waku-daemon` over authenticated, versioned WebSocket (`waku-protocol` types generated to TS for browser client); daemon owns SQLite tasks, attachments, git; 'queue or steer follow-ups while agent works', Git-backed checkpoints/rewind. gpui from private fork `egoist/zed` branch `waku-webview` (PR #61945 layered scene rendering so menus draw above native WKWebView), `nucleo-matcher`, `pulldown-cmark 0.13`, `ratex-*` math, `ropey =2.0.0-beta.1`, `rquickjs`, `alacritty_terminal`, `objc2-user-notifications`; Cargo comment: `test-support` must stay dev-only because it compiles a draw-every-notify loop into `flush_effects` (would cost a full frame per notify in release). Also notes GPUI doesn't read Windows animation preference (reads `SystemParametersInfoW` itself).

**RED (GPL-3.0-or-later).** AI assistant sidebar that 'drafts queries for approval', environment markers scaling confirmation, destructive statements graded before run — a concrete UX precedent for 'agent proposes, user approves'. UI from private `Flint` component lib; GUI↔backend via Command/Event channel bridge. NOTICE: GPUI dep tree links GPL-3 `zlog`, `ztracing`, `ztracing_macro`.

**Reviu (FSL-1.1-ALv2)** and **hunk/lgtm/GitComet/Arbor**: diff/review of agent edits (inline line comments sent back to agent; stage by hunk). Arbor workspace deps: `gpui 0.2.2`, `gpui_http_client 0.2.2`, `imara-diff 0.2`, `ropey 1.6`, `syntect 5.3`, `rmcp` (MCP server), `portable-pty`, `alacritty_terminal` (zed fork), `codspeed-divan-compat` benchmarks (crates/arbor-benchmarks).
**Hi-level read of others:** Farcaster, Lumi, Hadron, OxiMux, Rabbitty, Runner, Vibex, Codux, DBFlux (MCP governance) are agent *orchestrators wrapping CLIs/terminals*, not LLM-API chat UIs; none implements OpenRouter/OpenAI-compat chat directly (not verified per repo).

### 2.4 Component libraries (non gpui-kit/gpui-component)
- **Base GPUI (LukeTandjung/base-gpui, MIT, 92★, 19 commits).** Truly headless/unstyled port of Base UI: accordions, dialogs, buttons, checkboxes, comboboxes, menus, popovers, selects, sliders, tabs, toasts, tooltips. Consumed as git dep with exact zed rev: `base-gpui = { git }`, `gpui = { git = zed, rev = "1d029c5ff565…" }`; `base_gpui::init(cx)`. docs/component-architecture.md (read in full): per-component deep `Runtime<T>` (plain struct, unit-testable without a window) + thin `Context<T>` (Entity + Rc<Props> + controlled marker) + parts; state mutates only in root render (`sync_children`+`reconcile`) and event handlers; `style_with_state` callbacks; key handling through actions + `key_context`; measurements via `Div::on_children_prepainted`. Good model for a custom palette/list if pile avoids gpui-kit styling. NOTE name collision: this is **not** longbridge's `gpui-base` (unstyled layer of gpui-kit).
- **gpui-base (longbridge) used directly:** Zeron (git fork rev 4764fd0 of zeronsh/gpui-component) and Steward (`gpui-base = "=0.7.0"` listed in workspace deps alongside gpui-component =0.7.0; I did not see Steward source importing it directly — only the dependency line). Per prior pile research gpui-kit = gpui-base + gpui-component.
- **Bezel (crabtalk).** Style via environment (`Theme::of(cx)`, `Brand{tint, accent, radius}` hue-rotation keeps contrast; `cx.set_palette`), builder traits `Buttons` etc.; requires its own `bezel-gpui` fork (`gpui = { package = "bezel-gpui", version = "0.3" }`); real app Cydonia; ships agent SKILL.md and llms-full.txt.
- **adabraka-ui (MIT).** 85+ components, requires `adabraka-gpui` fork + **nightly**; has code editor (rope offset bugs fixed in 0.3.x). Dormant ⚪ (last release Feb 2026 per its README).
- **guise (wess, 132★).** Previously measured in pile research: all-components gallery 7.82 MB stripped; Mantine-style tokens.
- **gpui-tea (Apache-2.0).** Model/Command/Subscription runtime; keyed latest-wins async commands with stale-completion ignore, queue backpressure policies, Program entity cancels effects on drop — directly applicable to streaming-request cancellation semantics.
- **gpui-hooks, gpui-nav, gpui-router, Zopra, declarative-gpui, GPUIX** — ergonomic layers; not evaluated beyond README one-liners.
- **ratex-gpui, gpui-pdf, gpui-whiteboard, gpui-bidi, os-spellcheck, os-cursors** (all in Zorite repo): reusable niche crates; `os-spellcheck` (NSSpellChecker/ISpellChecker) and `gpui-bidi` are the interesting ones for a prose editor.

### 2.5 gpui-base direct users / GPUI consumption matrix (as read)
| Project | GPUI source | Component lib |
|---|---|---|
| ropy | crates.io `gpui 0.2.2` | gpui-component 0.5.1 |
| vellum | `gpui 0.2.2` | gpui-component 0.5.1 |
| hi5 | `gpui 0.2` | gpui-component 0.5 |
| arbor | `gpui 0.2.2` | own |
| steward | `gpui-pre =0.3.7` (+ `gpui-pre-platform`) | gpui-component =0.7.0, gpui-base =0.7.0 |
| zorite | `gpui-pre 0.3` (lock = 0.3.2 zed@801c087) | gpui-component =0.6.0, gpui-kit-assets =0.6.0 |
| fulgur | via `gpui-kit 0.7.0` (+ `gpui-pre-reqwest-client 0.3.7`) | gpui-kit |
| gpui-devtools 0.5 / zorite-editor 0.11 | `gpui-pre 0.3` | — |
| scratchpad | zed git (unpinned in Cargo.toml; Cargo.lock holds rev) | gpui-component git rev f078910 |
| tty7 | zed git rev (reqwest_client rev 1d217ee) | gpui-component |
| base-gpui | zed git rev 1d029c5 | none (headless) |
| loungy | old zed git | none |
| fast-forward | zed git | none |
| waku | fork egoist/zed `waku-webview` | own |
| zeron | fork zeronsh/zui rev 0966d06 | gpui-base fork + own ui |
| bezel | `bezel-gpui 0.3` fork | bezel |
| adabraka-ui | `adabraka-gpui 0.3` fork | adabraka |
No project in the README list uses `gpui-ce`; I did not check each of the ~120 entries. Steward's decision log (2026-10-03) states the key constraint: gpui-component 0.7 depends on exact `gpui-pre` snapshot, so 'git gpui + latest gpui-component' yields two gpui type graphs and fails to compile; crates.io 0.5.1 of gpui-component binds crates.io gpui 0.2.2.

### 2.6 Testing / perf tooling
- **gpui test harness (hi5).** `#[gpui::test]` + `TestAppContext`/`VisualTestContext` with stub text system (fixed glyph metrics, no rasterization), `simulate_click`, `simulate_keystrokes("down down enter")`, `simulate_event(ScrollWheelEvent)`, `run_until_parked`; `ui::probe` names bounds so tests click named elements; null backend & `Tray::null()`; `[[bin]] preview` renders every screen from fixtures and 'photographs itself' for real-font visual checks (crates/hi5-gpui/Cargo.toml, src/testing.rs). Needs dev-dep `gpui = {features=["test-support"]}`; Waku warns test-support must be dev-only.
- **Scratchpad.** `criterion` with gpui `bench` feature and `gpui_platform` `test-support` headless Metal renderer (Cargo.toml `[[bench]] document_render`): measures frame, layout/prepaint/paint CPU phases, GPU completion/readback at 10/100/250 blocks; baseline file records steady frame ≈0.7–1.1 ms, cursor jump ≈4.2–4.4 ms of which ≈3.4 ms prepaint = cold syntax-styled text shaping; a rejected optimization is documented. Python `scripts/run-benchmarks.py` samples RSS/CPU/disk I/O per scenario with JSON schema; 120 Hz (8.33 ms) budget.
- **gpui-fps HUD** (gpui-kit crate, used by Zorite behind `--features fps`): frame trace, P95, dropped frames, CPU/GPU/memory.
- **gpui-devtools 0.5** (MIT): `gpui::inspector` feature + element picker, box model, source locations, quick style edits; default ⌘⌥I; gate behind `devtools` feature; must match `gpui-pre 0.3`.
- **Steward** benches via PostMessage-injected hotkey + window polling (`bench-resident.ps1`); **tty7** `scripts/bench` reproducible terminal benchmarks; **Zeron** `mem-smoke.sh` thresholds (idle <40 MB engine, stream-retention <3× raw, reopen p95 <100 ms, idle creep <1 MB/10 min); **Arbor** `codspeed-divan-compat`.
- **gpui-storybook** (stayhydated): README raw URL 404 (not read); **GPUI Kit Canvas**: browser-based layout designer (not read).

## 3. Patterns across projects

**Text input / editor.** Three tiers appear: (1) use gpui-component/gpui-kit `Input`/`Editor` (Scratchpad, Fulgur, Vellum's focused-block, tty7 code panel) — rope-backed (`ropey 2.0.0-beta.1` pinned), tree-sitter, built-in undo, IME; (2) copy gpui's `examples/input.rs` (EntityInputHandler + `shape_line` + custom Element) and grow it: Zeron composer, Steward launcher input (IME composition underline), zorite-editor (multi-line, wrap, markdown), Loungy (pre-IME crude version); (3) rope + own model (Vellum, adabraka, zlyph-core). Common design rules: byte offsets internally, UTF-16 conversion at the IME boundary, `unicode-segmentation` for grapheme caret moves, wrapped lines cached from last paint for hit-testing, coalesce undo of consecutive single-grapheme edits, windowed painting for long docs, auto-grow height for embedding in scroll views. Undo implementations are snapshot (zorite-editor) or transaction (vellum). Hand-rolled editors repeatedly hit UTF-8 offset bugs (adabraka v0.3.1/0.3.3 fixes; Steward needing IME fixes on Windows).

**Palettes.** Fuzzy match with `nucleo`/`nucleo-matcher` (Loungy, Steward, Waku, Zeron) or `fuzzy-matcher` (Fast Forward); ranking = score + frecency; palette search box = reused composer/input entity with distinct `key_context` so Up/Down/Enter bubble (Zeron "PaletteSearch"); command palettes list shortcuts (Zorite, Vellum, tty7 'Search Everywhere' including past sessions); gpui-kit `Command` is substring-only (prior pile research). Virtualized lists: gpui-component List broke on Windows in Steward (replaced with simple div for ≤8 rows) — watch for platform quirks.

**Hotkeys/tray/resident.** Pattern: external crate callback → channel → `cx.spawn` loop (50 ms poll in Loungy, 10 ms in Steward, async stream in hi5). macOS: accessory policy + NSPanel PopUp + non-activating panel needs explicit `cx.activate(true)` + focus; hide-on-blur via `observe_window_activation` (Loungy) or blur handler (hi5); modifier-only hotkeys need CGEvent/NSEvent monitors (Fast Forward), global-hotkey can't. User-rebindable global hotkeys: record via `App::intercept_keystrokes` (Steward), convert `Keystroke`→HotKey string, register-then-persist with rollback.

**Streaming UI.** Background parse → coalesced foreground updates; block-granular rows; analytic height cache; append-incremental markdown reparse; fade-in as paint-only veil; delta frames not whole-transcript clones; bounded channels.

**Dependency hygiene.** Everybody has to pin exact GPUI snapshots in lockstep with component lib; forks are common (Waku, Zeron, Bezel, adabraka) for missing features (layered scene rendering, blur, atlas eviction). Release profile consensus: `lto` (thin/fat), `codegen-units=1`, `panic=abort`, `strip`; dev profile `[profile.dev.package."*"] opt-level=2/3`; `runtime_shaders` to avoid needing full Xcode.

## 4. Implications for pile

1. **Editor choice just got a third option:** `zorite-editor` (MIT, crates.io) is a ready markdown editor with live-preview, soft-wrap, IME, coalesced undo, rich events — usable as a dependency or as the reference to copy from, but it forces `gpui-pre 0.3.x` (same snapshot as the rest of the graph) and uses String+snapshot undo. If pile adopts gpui-kit 0.7.x (also gpui-pre), this is version-compatible only if both resolve to the same `gpui-pre`; check gpui-kit's lock (zorite's README explicit instruction: read `gpui-pre` version from gpui-kit's Cargo.lock). Source-mode via gpui-kit `Editor` remains the cheapest path; zorite-editor if live-preview markdown is wanted.
2. **Agent proposals ('agent never co-edits'):** adopt Vellum's rope-as-source-of-truth + external-change/conflict handling and Reviu/RED's review-before-apply UX; render proposals in a separate pane; keep note buffer read-only/locked while a proposal is pending.
3. **Command bar:** build on a reusable input entity with its own `key_context` (Zeron's PaletteSearch trick) + `nucleo-matcher` ranking + frecency; drive entries from `Action`s. Prefer that to gpui-kit `Command` (substring only).
4. **Resident + global hotkey + tray:** copy hi5's `platform/{panel,tray,hotkey,autostart,dismiss,screens}.rs` pattern (MIT) — tray-icon + global-hotkey + objc2 accessory policy + NSPanel PopUp; mind that hi5 targets `gpui 0.2.2`; verify `set_activation_policy`/`request_windowing` in current gpui-pre removes the objc2 hack (platform.rs on main lists them per earlier research; hi5's comment is about 0.2.2). Reminders when UI closed: either keep the process alive hidden (Steward/hi5 model: hidden window kept alive for 14–21 ms summon; lazy-GPUI alternative cut idle RSS to 2.9 MB but first summon 0.5–4.5 s) or split a daemon (tty7/Waku/Zeron) — for 'single process, small footprint', hidden-window residency is the documented trade-off; budget ≈95–105 MB RSS (Steward Windows) / tty7 GUI 105 MB cold.
5. **Thread/stream UI:** follow Zeron: `list()` bottom-aligned, block-level rows with stable ids, `pulldown-cmark` incremental append reparse on background tasks, stream chunk coalescing (~120 ms commits), cap transcript copies; use gpui-kit `TextView::push_str`/`stream_fade` as the cheaper start. Consider `zeron-text`-style analytic height only if list jank appears.
6. **Cancellation/streaming semantics:** gpui-tea's keyed latest-wins commands (stale completions ignored; Program drop cancels tasks) maps to OpenRouter request supersession; or just use GPUI `Task` drop-cancel + request ids.
7. **Allocator/memory:** if using mimalloc, pin v2 (not v3) and measure; image assets need explicit eviction (`remove_asset`) — GPUI atlas tiles for raw-bytes images leak until window close (Zeron follow-up). Add an RSS smoke script early (Zeron mem-smoke / Scratchpad harness).
8. **Testing:** adopt hi5's Harness pattern (TestAppContext + named probes + null backends + preview binary) and Scratchpad's criterion+headless Metal bench; add `gpui-devtools` and `gpui-fps` as dev-only features.
9. **Release profile & build:** `runtime_shaders` on gpui_platform (no Xcode metal needed), `font-kit` on macOS, lto/cgu=1/abort/strip; dev deps opt-level.
10. **Licensing check is a gating item** (see risks): GPL zlog/ztracing in some GPUI snapshots.
11. **Agent-friendly repo:** Scratchpad and Bezel ship `.agents/skills/gpui*/SKILL.md` (GPUI usage references) — reusable for pile's own development workflow.

## 5. Open questions / risks
- **GPL contamination:** RED's NOTICE (https://raw.githubusercontent.com/vojir-mikulas/red/main/NOTICE) says GPUI's tree links GPL-3.0 `zlog`, `ztracing`, `ztracing_macro`; Zeron's fork states it removes 'GPL tracing crates'. I grepped zed main's `crates/gpui/Cargo.toml` and the first ~330 lines of gpui-pre 0.3.8's Cargo.toml.orig for those names and found none, but did not inspect `gpui_platform`/`gpui_util`/full dependency closure. **Run `cargo tree`/cargo-deny on the actual gpui-pre 0.3.8 + gpui-kit 0.7.1 lock before declaring pile's license.** Also Zorite/Waku/RED are GPL — don't copy code from them into a permissive repo (hi5 MIT, Steward MIT, ropy MIT, Zeron MIT, zorite-editor MIT, tty7/Fulgur Apache-2.0 are copyable).
- **Version lockstep:** gpui-pre snapshots published ~weekly; zorite/steward/devtools all emphasise exact pins; `zorite-editor` and `gpui-devtools` bind to specific `gpui-pre` minor — compatibility must be re-checked each gpui-kit bump. crates.io `gpui 0.2.2` is a separate, incompatible graph (hi5/ropy/vellum/arbor use it).
- **hi5's workarounds were written against gpui 0.2.2;** whether current gpui-pre fixes position setting / accessory policy / `Display::bounds` origin is unverified here.
- **Windows/Linux quirks** are mostly irrelevant (macOS first) but Steward's notes (`App::hide` no-op on Windows; IME association) show GPUI's text input path has platform-specific bugs; on macOS, check CJK IME composition in any custom editor.
- **Hotkey fidelity:** `global-hotkey` uses raw keycodes while GPUI reports logical keys (Loungy note) — rebinding UI must map carefully; modifier-only triggers unsupported.
- **Sandbox/notarization:** macOS notifications need a bundled, signed app (tty7/hi5 handle via notify-rust/NSUserNotification; Zeron/Waku use UNUserNotificationCenter via objc2). Not verified for GPUI's own `show_system_notification`.
- **Unread / unverified:** Moeka, NearWord, Delta (closed), Farcaster, Lumi, Codux, DBFlux, Hadron, hunk, lgtm, Navop, zedis internals; gpui-storybook README (404); Ely, GPUIX, guise (only prior-report data), gpui-hooks/nav/router; Steward's actual `crates/app/src` files (grep of GitHub tree page returned no matches; facts come from docs/architecture.md decision log). Star/license data for those are from the awesome-gpui README only.
- **zorite-editor scaling:** snapshot undo clones whole document; windowing exists for paint but not for text storage; no published perf numbers for large notes. Test with pile's expected note sizes.
- **No project in the list implements an OpenRouter/OpenAI-compatible direct-API chat client** that I found; closest are Zeron/Waku (CLI-agent wrappers with typed protocol) and RED's `red-ai`/`red-acp` (direct Claude API + ACP) — pile's provider layer will be original work (reqwest SSE via gpui `http_client`/`reqwest_client`, per earlier research).