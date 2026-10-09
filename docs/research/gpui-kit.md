# GPUI + gpui-kit — stack research

Research snapshot, 2026-10-08. Sources read: gpui-kit.com docs, longbridge/gpui-kit repo + Cargo manifests, zed gpui platform.rs, lib.rs/crates.io, GPUI markdown-editor projects.
Claims carry their source URL or file:line; `[INFERENCE]` marks unverified guesses. Feeds `docs/PLAN-*.md`; do not edit to track drift — re-research instead.

---

All facts below were read from the cited URLs in this session (today = 2026-10-08). Items marked [INFERENCE] are my guesses.

## 1. gpui-kit.com

**Key finding: gpui-kit IS gpui-component, rebranded and restructured.** Fetching `https://github.com/longbridge/gpui-component` returned the repo `longbridge/gpui-kit` (16,510 stars, 1,013 forks, 93 issues, license listed as 'Other' by the API but README/Cargo say Apache-2.0). The crates.io `gpui-component` page lists homepage gpui-kit.com and repository github.com/longbridge/gpui-kit (https://raw.githubusercontent.com/longbridge/gpui-kit/main/crates/component/Cargo.toml). Paperoll's Cargo.toml still points at the old `longbridge/gpui-component` git URL (GitHub redirects). So the task's item 2 comparison collapses: there is one project with three layers.

**What it is.** README: 'a comprehensive Rust desktop application framework' with `gpui-kit` (the one crate apps depend on) -> `gpui-base` (unstyled behaviour/state/infrastructure) + `gpui-component` (complete styled UI system); `gpui-shell` (JS extension runtime) is separate (https://github.com/longbridge/gpui-kit README).

**Version / cadence.** `gpui-kit = "0.7.1"` (crates.io release 2026-10-05). lib.rs: gpui-kit has 8 releases (0.1.0 Sep 3 2026, 0.6.6 Sep 21, 0.7.0 Sep 28, 0.7.1 Oct 5), 51.7k downloads/month; gpui-component has 26 releases (0.1.0 Feb 2025, 0.5.0 Dec 2025, 0.5.1 Feb 2026, 0.6.6 Sep 2026, 0.7.1 Oct 2026), 80.9k downloads/month, 'used in 53 crates' (https://lib.rs/crates/gpui-kit, https://lib.rs/crates/gpui-component). GitHub releases: v0.5.0, v0.5.1(-preview0), v0.6.0/.1/.2/.4/.6, v0.7.0, v0.7.1. v0.7.0 notes say '77 commits to main since this release' at time of fetch and list explicit **Breaking Changes** — the API still churns (~weekly releases; Cargo.toml comment says a weekly release once broke apps, hence exact `=0.3.8` pin). Maintenance: very active; 96 contributors; used to build Longbridge Pro (commercial, shipped). Maintainer huacnlee (Jason Lee). Has `.claude/`, `AGENTS.md`, and 'skills for AI coding agents' (`npx skills add longbridge/gpui-kit`).

**License.** Code: Apache-2.0. Docs prose also CC BY 4.0. Built on GPUI (Apache-2.0); Lucide icons; design from shadcn/ui.

**Install.**
```toml
[dependencies]
gpui-kit = "0.7.1"
```
```rust
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;
fn main() {
  application().with_assets(assets::Assets).run(|cx| {
    init(cx);
    open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| HelloWorld)).expect("window");
  });
}
```
`open_window` always wraps content in a Base `Root` that owns dialog/sheet/notification layers (https://gpui-kit.com/docs/getting-started). Requirements (https://gpui-kit.com/docs/installation): **macOS 15 or later** (notable for distribution reach), Xcode CLT; Windows 10+, VS2022 C++ + CMake; Ubuntu 24.04 apt packages (fontconfig, wayland, xkbcommon-x11, vulkan, webkit2gtk-4.1 etc.); Rust ≥ 1.92. Dev-profile tip: opt-level 3 for gpui-pre, gpui-component, rustybuzz, taffy, ttf-parser.

**Component list relevant to pile** (https://gpui-kit.com/docs/components/):
- **Command** — command palette: `Command`, `CommandGroup`, `CommandItem`, `CommandState`; groups, separators, `Action`-derived keybinding hints (`CommandItem::action(Box::new(...))` and default row shows `Kbd` hint from the keymap), keyboard nav, `searchable(false)` quick-actions mode, `on_query/on_select/on_confirm/on_cancel`, async/remote results by rebuilding entries from the owner view plus `state.set_loading(true,...)`, composable into `window.open_dialog` for a ⌘K sheet. Search is **case-insensitive substring only** on label + keywords (no fuzzy) — we would need our own fuzzy matcher via `on_query`+owner-held entries (https://gpui-kit.com/component/command). v0.7.0 notes: Command retains measured rows/results across parent rerenders.
- **Input / Textarea / Editor** (three tiers): `Input` single-line (validation, masks, clean_on_escape, context menu, `on_paste` hook); `Textarea` ordinary multi-line (`rows`, `auto_grow(min,max)`, `soft_wrap`, `searchable`, `submit_on_enter`, atomic inline tokens for @mentions/file refs, paste hook for images — a ready-made agent-composer building block); `Editor` source-code control (tree-sitter highlighting, gutter/line numbers, folding, show_whitespaces, built-in Cmd-F search/replace panel, multi-cursor + column select, decorations (`TextDecorationCollection`, `RangeDecorationCollection` — paint-only fill/frame over UTF-8 byte ranges that follow edits; good for 'agent-suggested range' review overlays), language rules `set_language_config`, auto-close, smart-indent) (https://gpui-kit.com/component/editor, /textarea, /input).
- **TextView** — Markdown + simple HTML rendering, selectable, code-block actions, plugins, `stream_fade(true)` for token streaming, `push_str` append API, `set_range_highlights`/`reveal_range`/`selected_source_range()` (source-aware selection mapping rendered->markdown bytes), `max_lines`, `on_link_click`. Canonical impl lives in gpui-base. Markdown parsing uses the `markdown` 1.0 (markdown-rs) crate (component Cargo.toml). (https://gpui-kit.com/component/text-view)
- **VirtualList / List / Tree / DataTable** — virtualized (`v_virtual_list`, variable item sizes), `MessageScroller` ('tail-following virtualized message list'), `Message`, `Bubble`, `Marker`, `Attachment` (progress/retry/remove), `Questionnaire`, `Spinner`, `Skeleton` — i.e. chat/agent-thread UI parts are built in (v0.6/0.7 additions).
- **Dock** (tabs, splits, serializable layout), **Resizable**, **Sidebar**, **Tabs**, **Toolbar**, **StatusBar**, **Sheet**, **Dialog/AlertDialog**, **Notification** (in-app toasts via `window.push_notification`), **Popover/Menu/DropdownMenu**, **Settings** UI, **Form**, **Select/Combobox**, **Switch/Checkbox/Radio**, **DatePicker/TimeField/Calendar** (useful for reminders), **Kbd**, **Theme** (semantic tokens; 38 bundled presets incl. light/dark; `Theme::update(cx,...)`), **Speech** (dictation), **Image**, **Chart**, **Collapsible/Accordion**.
- Accessibility via AccessKit; headless UI test harness (`test-support` feature, `#[gpui_kit::test]`).
- Extras: `gpui-shell` (QuickJS JS extensions with capability grants) — [INFERENCE] interesting for 'user-managed skills' but heavy; skills as markdown files don't need it.
- Examples dir: `examples/editor` (LSP + tree-sitter-languages), `markdown`, `stream-markdown`, `dock`, `input`, `large-text`, `sidebar`, `text_selection`, `ai_recipes`, `speech`, `tig`, `brush`, `system_monitor` etc. (Cargo.toml workspace members list).

**Features of note** (crates/component/Cargo.toml): `tree-sitter`, `tree-sitter-markdown` (=tree-sitter-md 0.5.1), `tree-sitter-markdown-inline`, per-language `tree-sitter-<lang>` (rust, python, js/ts/tsx, go, json, yaml, toml, bash, html, css, sql, ...), aggregate `tree-sitter-languages`, `decimal`, `inspector`, `speech`, `gpui-fast`. Text storage: `ropey = "=2.0.0-beta.1"` (pinned beta!), `syntect` also in workspace deps (used for fenced-code highlighting in TextView per base docs), `similar` (diff), `notify` (file watching), `lsp-types`, `unicode-segmentation`.

**Binary size claim.** Comparison page: 'Minimal Binary Size' GPUI Kit ~12 MB vs Iced ~11, egui ~5, Qt ~20, Slint ~21; explicitly 'approximate references from different build conditions, not verified minimums' (https://gpui-kit.com/docs/comparison).

## 2. gpui-kit vs gpui-component

Same codebase; see above. Practical differences when choosing a dependency form:
- **crates.io `gpui-kit 0.7.x`** (preferred): pins matching `gpui-pre =0.3.8`, no git deps, no `[patch]`.
- **Old style (git deps on zed + gpui-component rev)** as used by paperoll/crabmd. Paperoll even **vendors a patched copy of `gpui-base`** (`vendor/gpui-base`, `PAPEROLL.md`) and uses `gpui = { git = zed }`, rev `a8d1d26…` for gpui-component — a sign that pinning against upstream moving targets hurts, and that people patch the toolkit locally (https://raw.githubusercontent.com/Envl/paperoll/main/Cargo.toml). crabmd pins gpui-component to rev `b4393e2…` on top of zed git (https://raw.githubusercontent.com/Blankeos/crabmd/main/Cargo.toml).
- Maturity: gpui-component (since Feb 2025, 16.5k stars, shipped in a commercial product) is by far the most mature GPUI component library. Alternatives surveyed in search results were small/personal: `gpui-ui-kit` (lib.rs), `pierreaubert/gpui-toolkit`, 'GPUI Box', 'guise' (wess), `iamnbutler/gpuikit`.
- Code editor with syntax highlighting: yes (Editor, tree-sitter, LSP completion/hover/diagnostics/code actions/GoToDefinition). Markdown rendering: yes (TextView). Virtual lists: yes. Docks: yes. All inside the same crate.
- Docs site: gpui-kit.com has per-component pages, core GPUI guides (Entity, Context, Render, Element, Focus, Action, Task, Window, Testing, Accessibility, Fonts, Assets, i18n, animation, coding guides). I did not verify whether the older longbridge.github.io/gpui-component site still resolves.
- Downsides: heavy dependency graph (lib.rs: gpui-kit ~72–170 MB of dependency sources, ~3.5M SLoC; gpui-component alone '170K SLoC, 8 MB'), shadcn aesthetic is opinionated (a minimal paperoll look will need theme tuning or building on `gpui-base`), frequent breaking changes, macOS ≥15 requirement.

## 3. GPUI itself

**Consumption.**
- crates.io `gpui` **0.2.2** (2025-10-22, Apache-2.0, Zed owners; earlier 0.2.0/0.2.1 Oct 2025); README says pre-1.0 with frequent breaking changes (https://crates.io/crates/gpui, https://lib.rs/crates/gpui). It is stale relative to Zed main (e.g. the notification API below is on main and in gpui-pre but not 0.2.2 [INFERENCE: 0.2.2 predates it; I did not diff]).
- `gpui-pre 0.3.8` (2026-10-05): 'gpui-pre snapshot of zed@279fe07', owned by Jason Lee (huacnlee), with sibling crates `gpui-pre-platform`, `-macros`, `-sum-tree`, `-reqwest-client`, `-web`. This is how gpui-kit gets GPUI from crates.io. Its docs list `show_system_notification`, `request_windowing`, `set_menus`, `set_dock_menu`, etc. (https://docs.rs/gpui-pre/0.3.8/gpui/struct.App.html).
- Zed git: `gpui = { git = "https://github.com/zed-industries/zed" }` + `gpui_platform = { git, features=["font-kit"] }` (paperoll, crabmd). In current Zed main, platform backends were split into a separate `gpui_platform` crate: macOS needs `font-kit` feature or GPUI falls back to a `NoopTextSystem` (window opens, no text!); Linux needs `wayland` and/or `x11`; Windows needs none (https://lib.rs/crates/gpui-pre).
- Forks: `gpui-ce` (community edition, 1.3k stars, diverging API, own examples/learn), `gpui-fast` (longbridge, retained-mode/incremental layout, v0.1.x, 'experimental', can be toggled via gpui-kit `gpui-fast` feature; claims unchanged-window CPU/frame 3.31ms -> 0.19ms on Linux release), `gpui-standalone` mirror, `gpui-unofficial` (iamnbutler), `adabraka-gpui` (tray/hotkeys).

**Platforms.** macOS (Metal), Linux (Wayland + X11, Vulkan), Windows (Win32/DirectWrite/DirectX); also wasm (`gpui-pre-web`) and experimental iOS/Android hooks in the Platform trait (`on_app_lifecycle`, `on_memory_warning`). Windows support issue #5394 closed completed 2025-10-16.

**Text system.** Platform-provided: macOS CoreText via font-kit (feature-gated), Windows DirectWrite, Linux cosmic-text [INFERENCE: adabraka dependency list shows cosmic-text optional on Linux; consistent with Zed]. Text rendered with a glyph atlas; `PlatformKeyboardMapper`, IME via `InputHandler`/`EntityInputHandler` (see upstream `examples/input.rs` — a minimal single-line text field, the canonical 'write your own text input' reference).

**Platform services in the `Platform` trait on Zed main** (https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/src/platform.rs):
- Present: `open_url`, `on_open_urls`, `register_url_scheme`, file dialogs (`prompt_for_paths`, `prompt_for_new_path`), `reveal_path`, `open_with_system`, `set_menus` (app menu bar), `set_dock_menu`, `add_recent_document`, `update_jump_list` (Windows), `set_activation_policy` (macOS Accessory = no Dock icon), `request_windowing` (headless/windowed switch), `prevent_idle_sleep`, `on_system_sleep/wake`, `on_thermal_state_change`, clipboard (+ Linux primary, macOS find pasteboard), **credentials (`write/read/delete_credentials` — OS keychain; useful for the OpenRouter key)**, `window_appearance`/`set_window_appearance`, `set_app_identity(identifier, name)`, and **system notifications**: `show_system_notification(SystemNotification{tag,title,body,actions})`, `dismiss_system_notification(tag)`, `on_system_notification_response` (body click or action button, with tag+action id). Tag-replace semantics; 'no-op on platforms without notification support or when delivery unavailable (e.g. authorization denied)'. The official example states **macOS only delivers notifications when run from an app bundle** (https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/examples/system_notifications.rs). Whether this is implemented via UNUserNotificationCenter on macOS: not verified from source [INFERENCE: tag/action/response/authorization-denied wording matches UNUserNotificationCenter].
- **Missing upstream: system tray / menu-bar status item, global (system-wide) hotkeys, autostart-at-login, single-instance lock.** My greps of the gpui crate for tray/hotkey/status_item returned nothing; Zed issue #5573 'System-wide macOS keyboard shortcuts don't work' is about in-app dispatch of OS shortcuts, not global hotkeys. `adabraka-gpui 0.5.1` (a fork, Feb 2026, single maintainer) adds `set_tray_menu`, global hotkeys (macOS yes, X11 XGrabKey, Windows RegisterHotKey, **not Wayland**), notifications (UNUserNotification / notify-rust), auto-launch, single instance, keep-alive-without-windows (https://docs.rs/crate/adabraka-gpui/latest). That is pinned to an old GPUI (blade/cocoa deps) so cannot be mixed with gpui-kit. Otherwise use side crates: `tray-icon`/`muda` (tauri-apps), `global-hotkey` — [INFERENCE: both need the main-thread/NSApp event loop which GPUI owns; integration on macOS likely workable because they only need a running NSApplication, but I did not verify]. `gpui-kit` itself has `NativeMenu` (objc2 NSMenu / Win32 popup menu) per component Cargo.toml comments, which is context-menu level, not tray.
- Keep-alive without windows: GPUI Application has `App::quit` and `on_window_close_quit` example; headless via `request_windowing` sets macOS `Accessory` policy. Closing last window quits by default in the examples [INFERENCE, depends on app code].

**Multi-window.** `App::open_window` (multiple), `windows()`, `window_stack()`, `active_window()`, example `move_entity_between_windows`. gpui-kit `open_window` helper returns `(AnyWindowHandle, Entity<V>)`.

**Actions & keymaps.** `actions!(ns, [A,B])` macro, `cx.bind_keys([KeyBinding::new("cmd-k", A, Some("ContextName"))])`, `.key_context("X")`, `.on_action(cx.listener(..))`, focus handles with `track_focus`; doc: crates/gpui/docs/key_dispatch.md. Keymap is code-defined; no built-in user keymap JSON loader (Zed's lives in the `settings` crate) — paperoll/gpui-editor implement their own (gpui-editor has `assets/default-keymap.json`). Keyboard layout awareness (`keyboard_layout`, `on_keyboard_layout_change`).

**Async.** `cx.spawn(async move |this, cx| ...)` on foreground (main thread, !Send ok), `cx.background_spawn(fut)` on a pool (Send+'static), `Task<T>` cancels on drop (store on owner or `.detach()`), `spawn_in(window,..)`, timers via `cx.background_executor().timer(dur)`. HTTP: `reqwest_client` / `http_client` crates (Zed). [INFERENCE: for OpenRouter SSE streaming, reqwest (gpui-pre-reqwest / reqwest_client) inside background tasks, forwarding chunks over a bounded channel to a foreground task that does `TextViewState::push_str` — exactly the `stream-markdown` example pattern, documented at https://gpui-kit.com/docs/task.]

**Entity model.** `Entity<T>` (Rc-like handle owned by App), `WeakEntity<T>`, `cx.new`, `entity.update(cx, |s, cx| ..)`, `cx.notify()`, `cx.observe/subscribe`, `EventEmitter<E>`, `Global`, view = `Entity<T: Render>`, `RenderOnce` components, `Subscription` drop = unsubscribe. Docs: crates/gpui/src/_ownership_and_data_flow.rs, docs/contexts.md.

## 4. Text-editing reality for a markdown editor

- Zed's `editor` crate is deeply tied to `project`, `language`, `multi_buffer`, `workspace`, settings etc.; it is not published as a library (neither gpui-kit nor others use it). [INFERENCE from the fact that every GPUI app surveyed re-implements editing; I did not read the editor crate's Cargo.toml.]
- **Option A — gpui-kit `Textarea` (plain) or `Editor` (code-style) with `.language("markdown")`** and `tree-sitter-markdown` feature: rope-backed (ropey 2.0 beta), IME, selection, undo, search/replace panel, soft wrap (Textarea `soft_wrap`), folding, decorations. It is a *source-mode* markdown editor (syntax-highlighted raw markdown), not WYSIWYG. Pair with `TextView` for a rendered preview (read mode). Lowest effort and most consistent with 'default markdown editor, small footprint'. Paperoll proves this in practice: each snippet is a gpui-component Input/Editor with Tree-sitter per-snippet highlighting (languages include Markdown), and `.md` file extension persistence.
- **Option B — custom editor on GPUI primitives.** GPUI's `input.rs` example, plus ropey/`xi-rope`/gap buffer, `tree-sitter-md` for block/inline highlighting, `pulldown-cmark` for parsing. Existing references: `iamnbutler/gpui-editor` (GapBuffer + syntect, selections, clipboard, JSON keymaps; 14 stars; built on gpui-unofficial); crabmd and markion below. Substantial work: IME, undo coalescing, wrapping, scrolling, accessibility.
- **Existing GPUI markdown editors (all small/WIP):**
  - `Blankeos/crabmd` — WYSIWYG-ish block editor 'feels like Notion with Vim/Helix bindings', GFM, slash menu, tables as grids, themes as JSON; uses `pulldown-cmark 0.13`, gpui from zed git + gpui-component git (tree-sitter-markdown/rust/js/python), MIT, 1 star, created 2026-08-29, 'Very WIP'; PERF.md has **no recorded numbers**. Explicit non-goals: no LSP/file tree/terminal/plugins.
  - `willmove/markion` — Edit / Visual Edit / Split Preview / Read modes, pulldown-cmark + syntect (two-face), workspace tree, outline, autosave+recovery snapshots, atomic same-dir writes, external-change detection, git sync, ships Win/Linux/macOS arm64; MIT, 20 stars. Good reference for *file safety* behaviour (atomic replace, conflict detection) relevant to pile's 'agent edits files, user edits files' model.
  - `Envl/paperoll` — scratchpad, GPL-3.0-or-later (**copyleft: do not copy code into a permissive project without checking license intent**).
  - `TheMysticLynx/gpui-notes`, `ehamiter/jid` (distraction-free writing), `opennote-org/opennote` (AI-native notes on GPUI, MIT) appeared in search; not read in depth.
- Rope crates: `ropey` (2.0.0-beta.1 pinned by gpui-kit; 1.x stable otherwise), `xi-rope`, Zed's `rope`/`sum_tree` (gpui-kit uses published `gpui-pre-sum-tree`). tree-sitter-md 0.5.1 (block+inline grammars), tree-sitter 0.26.13 in gpui-kit.
- 'Review other file types': Editor supports ~35 tree-sitter grammars (feature-gated, each adds binary size) — enable only needed ones; gpui-kit also has a `similar`-based diff support (`diff` test target exists; [INFERENCE] a diff/review view for agent proposals can be built from `similar` + Editor range decorations).

## 5. Binary size / memory data points

- guise (wess) gallery, **every component**, macOS arm64: release 13.86 MB -> **7.82 MB** after `strip="symbols"` (−2.5 MB), `panic="abort"` (−1.5 MB), `lto="fat"`+`codegen-units=1` (−1.7 MB); gpui + deps ≈ 4 MB fixed; bundled Lucide icon font 764 KB (https://wess.io/guise/performance.html). Idle CPU in release: 0.5–0.6% for static examples; **84%** for a gallery with looping animations (GPUI's `request_animation_frame` notifies the whole view — keep spinners/animation in isolated entities).
- gpui-kit comparison page: ~12 MB hello world (approximate, not rigorous) (https://gpui-kit.com/docs/comparison).
- gpui-kit pulls tree-sitter grammars, syntect, markdown-rs, rquickjs only if `gpui-shell` used. [INFERENCE: with only `tree-sitter-markdown` + a few languages, strip + LTO, expect ~10–20 MB; unmeasured.]
- Compile cost: lib.rs shows ~72–170 MB of crates source and ~3.5M SLoC across the dep tree for gpui-kit; first builds take 'several minutes'; Linux build needs 20+ system libs; macOS needs full Xcode for Metal shader compile unless `runtime_shaders` feature is used (gpui-editor README; gpui-kit workspace sets `runtime_shaders` on gpui_platform).
- Memory/RSS: **I found no published RSS numbers for GPUI apps.** guise notes undo history copies whole buffers (a design gotcha for custom editors) and TextEdit uses Vec<char> (4×). Needs local measurement.
- Dev-mode perf trap: debug builds are very slow; set `[profile.dev.package."*"] opt-level=2` or per-crate opt-level 3 for gpui*, taffy, rustybuzz, ttf-parser, tree-sitter (all three sources agree).

## Recommended stack

| Crate | Version / rev | Purpose | Maturity |
|---|---|---|---|
| `gpui-kit` | `0.7.1` (crates.io, Oct 5 2026), pulls `gpui-pre =0.3.8` | GPUI + base + styled components + icons in one dep | Most mature GPUI toolkit; weekly releases, breaking changes each minor; Apache-2.0 |
| `gpui-kit` features | `tree-sitter-markdown` (+ `tree-sitter-markdown-inline`), pick a few `tree-sitter-<lang>` (json, yaml, toml, rust, python, js/ts, bash); avoid `tree-sitter-languages` | Source-mode markdown editor + review of other file types | Works (paperoll proves); each grammar adds size |
| `gpui-pre-platform` (via gpui-kit) | `=0.3.8`, features `font-kit, x11, wayland, runtime_shaders` | Platform backends; `font-kit` mandatory on macOS | Snapshot of Zed, maintained by gpui-kit owner |
| Alt: `gpui` + `gpui_platform` git | zed main @pinned rev | Latest GPUI features | Breaks often; used by paperoll/crabmd; must pin rev |
| `gpui` (crates.io) | 0.2.2 (Oct 2025) | Official crates.io GPUI | Stale vs main; avoid combined with gpui-kit |
| `gpui-fast` (optional) | `gpui-kit` feature `gpui-fast`, gpui-fast 0.1.3 | Incremental/retained rendering, lower CPU | Experimental |
| `reqwest` (gpui-pre-reqwest / `reqwest_client`) | 0.12.15 | OpenRouter HTTP + SSE streaming on background executor | Established; gpui-kit pins its own fork name |
| `ropey` | `=2.0.0-beta.1` (pinned by gpui-kit) | Rope text (only if building custom editor) | Beta; stay on kit's pin |
| `pulldown-cmark` | 0.13 | Markdown parse for outline/links/skills frontmatter (kit uses `markdown` 1.0 internally) | Very stable |
| `notify` | 8.2 | File watching (external edit detection) | Stable (already in kit deps) |
| `similar` | 2.7 | Diff for agent proposals/reviews | Stable (already in kit deps) |
| `tray-icon` + `muda`, `global-hotkey` (tauri-apps) | not verified against GPUI | Menu-bar/tray + system hotkey, which GPUI lacks | [INFERENCE] feasible, unverified; Wayland has no global hotkeys |
| `cargo-packager` (+ `cargo-packager-updater` 0.2.3) | used by paperoll | Bundling, signing, auto-update | Used in paperoll release pipeline |
| `directories` | 6 | App data/config paths | Stable |

## Implications for pile

- **Treat 'gpui-kit' and 'gpui-component' as one dependency.** Depend on `gpui-kit = "0.7"` from crates.io; avoid git deps and avoid mixing in crates.io `gpui 0.2.2` (version skew). Commit `Cargo.lock`; upgrade deliberately and read release notes' Breaking Changes (v0.7.0 had many).
- Required macOS target is **15+** per gpui-kit docs; decide whether that is acceptable. [INFERENCE] The 'macOS 15' note may reflect testing rather than hard Metal limits; paperoll/crabmd use older minimums (crabmd bundle `osx_minimum_system_version = 11.0`).
- **Editor strategy:** start with `Editor` (language `markdown`) for notes and for 'review other file types' (set language by extension, read-only mode for review; `readonly(true)` keeps selection/copy/search). Use `TextView` for a rendered/read mode, and `Textarea` w/ tokens for the agent prompt composer. Do not plan on WYSIWYG block editing; crabmd/markion show it is a large effort.
- **Agent thread UI is mostly provided:** `Message`, `Bubble`, `MessageScroller` (tail-following virtual list), `TextView::stream_fade` + `push_str` for streaming, `Attachment`, `Questionnaire` (could model agent clarifying questions / permission prompts), `Marker`, `Spinner`. Pattern: background SSE reader -> bounded channel -> foreground Task -> `TextViewState::push_str`; guard with a request/replay id (documented pattern).
- **Command bar:** `Command` in a `Dialog`/`Sheet` gives a Cmd-K palette with action-derived key hints, but search is substring-only; implement fuzzy ranking ourselves and feed entries from the owner view. Bind to `Action`s so palette = keyboard map = menu.
- **'Agent does NOT co-edit the same note':** use `Editor` read-only or lock state while a thread references a note, show agent-proposed changes as a separate diff/proposal (via `similar`) and optionally paint with `RangeDecorationCollection` (paint-only, follows edits). File safety: copy markion's atomic same-dir write + disk-identity check + notify-based external-change detection since the agent/CLI may write files.
- **Reminders need OS delivery:** GPUI main/gpui-pre has `cx.show_system_notification` with actions and response callbacks, but macOS delivers only from a **.app bundle** (so dev-run reminders won't fire; need a bundle script like paperoll's `scripts/bundle.sh`) and call `set_app_identity` early. Timers: use `background_executor().timer` while running; for reminders when the app is closed, a menu-bar/background mode is needed and GPUI has no tray — options: `tray-icon` crate, `set_activation_policy(Accessory)`/`request_windowing(headless)` to keep running with no windows, or a separate launchd/systemd helper [INFERENCE]. Global hotkey to summon the pad (a paperoll/Heynote-like flow) also requires an external crate; not possible on Wayland.
- **BYO OpenRouter key:** store via GPUI `write_credentials`/`read_credentials` (OS keychain) rather than a plaintext config; user skill files and settings as plain files with `notify` watching.
- **Minimal aesthetic (paperoll-like):** paperoll uses gpui-component plus `highlight-theme*.json` and custom `app_theme.rs`; the Theme system (semantic tokens, 38 presets, `Theme::update`) and `appearance(false)` on Input allow stripping chrome. Building on `gpui-base` would give full visual control but more code.
- **Footprint:** set release profile `lto="fat"`, `codegen-units=1`, `panic="abort"`, `strip="symbols"`; enable only needed tree-sitter grammars; avoid looping animations in large views (use isolated entities); set dev profile opt-level for GPUI deps. Expect ~8–15 MB binary [INFERENCE based on guise 7.8 MB + grammars]; measure RSS ourselves.
- **Licensing:** gpui-kit/GPUI Apache-2.0 is compatible with an open-source release of any license; paperoll is GPL-3.0 (inspiration only, don't copy code unless pile is GPL-compatible).
- Tests: gpui-kit offers headless UI integration testing (`test-support`, `#[gpui_kit::test]`, `VisualTestContext`) — useful for keyboard-first flows.

## Open questions / risks

1. **API churn & lockstep pinning:** gpui-pre snapshots are exact-pinned; any GPUI feature we need from newer Zed main (e.g. fixes) needs gpui-kit to bump, or we fork/patch (paperoll vendors gpui-base). Bus-factor: gpui-pre is published by one maintainer, not Zed.
2. **Tray / global hotkey / run-in-background / autostart** are absent upstream; need side crates or fork — unverified interplay with GPUI's main loop. Wayland global hotkeys impossible.
3. **macOS notifications require bundled app + user authorization;** unverified how `show_system_notification` behaves on Linux/Windows in gpui-pre 0.3.8 (docs say no-op where unsupported). Test early.
4. **macOS 15+ requirement** from docs and Linux packaging complexity (Vulkan driver required; headless/VM Linux won't open windows).
5. **No RSS/startup data** for GPUI apps found; crabmd's PERF.md is empty; the 12 MB figure on gpui-kit.com is self-described as approximate. Idle-CPU risk from animations (guise: 84% in gallery).
6. **Editor limits:** Editor is code-oriented (no WYSIWYG, no markdown-aware list continuation unless we add it? — not verified in docs I read; the editor doc lists auto-close pairs and smart-indent via regex rules, with 'onEnterRules' explicitly not supported yet). Check IME/CJK, soft-wrap of long prose lines in `Editor` vs `Textarea` (Textarea documents `soft_wrap`; Editor soft-wrap not confirmed in what I read — the release notes mention 'soft wraps' in decorations, suggesting support), and undo-history memory.
7. **Ropey 2.0 beta pin** and heavy dependency tree (~3.5M SLoC) → long cold builds/CI times.
8. **Command palette has substring match only;** fuzzy search, recents, nested sub-commands (agent actions, skills) would be our own code.
9. gpui-kit.com was only partially crawled: I read landing, components index, getting-started, installation, comparison, and the Editor/Command/TextView/Textarea/Input/Task pages (Editor/Command/TextView/Input pages truncated at ~300 lines of 380–540). Not read: Dock, Theme, Root, Window, Action, Focus, Settings, Accessibility, base/* docs, gpui-shell, mobile/webview pages. Crates.io JSON API returned 403, so crate versions came from lib.rs/crates.io mirror pages.
10. Delta/fx interaction-model research is out of scope here; nothing in this report depends on it.