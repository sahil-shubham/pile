# Icons: what GPUI can draw, which set, where they go, and how to build them

Research for Sahil, 2026-10-31: *"I want icons and not just through the menu. Shareability, and trees."* No product
code changed and nothing was built (a timing benchmark was running). Repo citations are `file:line` as of today.
GPUI's own sources are the registry copies pile builds against (`Cargo.lock`: `gpui-pre 0.3.9`, `gpui-pre-apple
0.3.9`, `gpui-pre-wgpu 0.3.9`), cited as `gpui-pre-0.3.9/src/…` and so on, under
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`. `[INFERENCE]` marks what I concluded but didn't observe.
Mockups and their HTML sources are in [`icons/`](icons/).

**Built, 2026-10-31,** with every recommended default (decisions 1–7: Lucide at 1.5, Share hidden on days, the
tree's C, stems under their day, the shared dot, both iPhone buttons), and decision 3 changed: Share has **⌘⇧S**,
free in every keymap (gpui-base's, pile-editor's, the image viewer's; pile's Vim takes no ⌘ keys) and meaning
nothing else in pile, which has no Save As. The icons are Lucide 1.43.0 as gpui-kit-assets 0.7.3 vendors it (the
version already in the registry), not 1.66.0; the seven shapes are the same. Code: `crates/pile/src/icon.rs`,
`pad/nav.rs`, `pad/titlebar.rs` (the bar as a cached view, render-cost.md E2), `sidebar.rs`; tests in
`tests/{back_forward,share,sidebar,touch,titlebar,icon_renders}.rs` and the XCUITest's top-bar tap.

## Summary

| Question | Recommendation |
|---|---|
| Can GPUI draw icons here? | Yes. `svg()` and `Window::paint_svg` are in gpui-pre on both platforms. An icon is rasterized **once per (name, device size)** into the glyph atlas as an alpha mask and tinted at paint time, so colour changes and fades cost nothing. Steady state per icon per frame: one hash-map lookup and one sprite. |
| How pile should load them | **Static bytes, no `AssetSource`.** pile registers none, and the iPhone's `gpui-mobile` has no way to register one. A small pile `Icon` element calls `paint_svg` with a `&'static str` key and `include_bytes!` data: no allocation per frame, it works in headless tests, and it needs no vendor patch. Don't use `svg().data(..)`, which hashes, formats and copies the bytes on every frame. |
| Which set | **Lucide** (ISC; the chevrons come from Feather, MIT), shipped with **stroke 1.5**, which draws a 1 pt line at 16 pt, the weight of 12 pt Iosevka in the title bar. Seven files, 1.7 KB. Phosphor Regular is a close second. Heroicons doesn't have a sidebar icon. SF Symbols are ruled out: GPUI has no way to draw them tinted, they're Apple-only by licence, and pile's repo is Apache-2.0. |
| Title bar (Mac) | Left, after the window buttons: **sidebar toggle**, then **‹ ›** drawn as icons. Right: **Share**, on notes only (never on day pages), with an accent dot once the note is public. All muted at rest and brightened under the pointer with the existing `Fade`, each with a tooltip and an accessibility label. Nothing else. |
| Menu-only items | Only two are reached often and have no visible way in: **Share** (no key, and no way at all on the iPhone) and the **sidebar** (⌘⇧L, invisible). Both get icons. Every other item stays in the menus (table in §3.1). |
| File tree | **C:** a disclosure chevron on what opens, and a small icon only on files that aren't pages (images, PDFs, others). Pages stay bare, folders keep their `/`, names keep their extensions. No folder or calendar icon repeated down 636 day rows. Nesting stems under their day ("trees") is shown in the mockup as a separate choice. |
| Sidebar tabs | **Keep the words** Files · Outline · Threads. |
| iPhone top bar | **Sidebar** at the left and **Share** at the right on notes, each a 44 pt target with an 18 pt glyph, muted, tinted while pressed. The date stays centred. |

## 1. How GPUI draws an icon here

### 1.1 The element

- `svg()` is a plain GPUI element (`gpui-pre-0.3.9/src/elements/svg.rs:27-36`). It has three sources:
  - `.path(name)`, which pile's `AssetSource` would load;
  - `.external_path(file)`, read from disk through the asset cache;
  - `.data(bytes)` (`svg.rs:39-62`).
- **It paints only if its own style has a text colour** (`svg.rs:150, 162-163, 182`): `if let Some(color) = style.text.color`. An `svg()` without `.text_color(..)` draws nothing.
- All three paths end in `Window::paint_svg` (`gpui-pre-0.3.9/src/window.rs:4983-5042`). It is public, so an app can call it from its own element.

### 1.2 Rasterized once, cached by name and device size

- `paint_svg` snaps the bounds to device pixels (`window.rs:4995`, `snap_bounds` at `:3289-3299`). It keys the raster by **`RenderSvgParams { path, size }`**, where size is the device size times `SMOOTH_SVG_SCALE_FACTOR` = 2 (`window.rs:4997-5002`; `svg_renderer.rs:80-88`).
- It asks the sprite atlas `get_or_insert_with(AtlasKey::Svg(params))` (`window.rs:5004-5015`).
  - **On a hit, nothing is rendered.** `AtlasState` returns the stored tile from an `FxHashMap` (`gpui-pre-0.3.9/src/platform.rs:1801-1820`).
  - **On a miss** it calls `SvgRenderer::render_alpha_mask` (`svg_renderer.rs:231-262`). That function:
    1. loads the bytes, from the data passed in or else from the `AssetSource`;
    2. **parses them with usvg every time** (`:264-267`);
    3. rasterizes with resvg (`:270-307`);
    4. keeps only the alpha channel (`:246-250`);
    5. uploads it into a **monochrome** atlas texture: `AtlasKey::Svg` → `AtlasTextureKind::Monochrome` (`platform.rs:1718`), `R8Unorm` on wgpu (`gpui-pre-wgpu-0.3.9/src/wgpu_atlas.rs:200`).
- **Tiles are never evicted.** They stay until `remove` is called (`platform.rs:1822-1826`). GPUI's only caller is `Window::drop_image`, for images (`window.rs:5175-5185`), so an SVG tile stays for the window's life. A 16 pt icon on a 2x screen is a 64×64 R8 tile, 4 KB. Seven icons at one size come to 28 KB of GPU memory. A window moving to a 1x display adds 16 KB more at that size.
- **Fonts aren't loaded** for icons. The system font database is built lazily inside usvg's font resolver (`svg_renderer.rs:131-149`), which only text needs. Icons without `<text>` never trigger it `[INFERENCE from the resolver being the only caller of the font database]`.
- **What a frame costs once warm.** For each icon in the steady state, a frame costs:
  - one layout node;
  - one hash of the key (a short string plus two integers) under the atlas mutex;
  - one `MonochromeSprite` pushed into the scene (`window.rs:5032-5040`).

  This is the same machinery a glyph of text uses, so it's comparable to the `‹` character it replaces `[INFERENCE: not timed; no builds today]`.

### 1.3 Tinted with any colour, for free

- The colour isn't part of the cache key. It goes on the sprite (`color.opacity(element_opacity)`, `window.rs:5037`).
- Metal multiplies it by the mask: `color.a *= sample.a` (`gpui-pre-apple-0.3.9/src/shaders.metal:658-673`).
- So pile's existing fade (`pad/fade.rs`: 150 ms to brighten, 200 ms to dim) can mix muted → ink every frame, as `nav.rs:94-98` does for the chevrons, and nothing is re-rasterized.
- **iPhone difference.** wgpu (the iPhone renderer through `gpui-mobile`) runs monochrome sprites through the same contrast and gamma correction as text (`gpui-pre-wgpu-0.3.9/src/shaders.wgsl:1248-1257`). The same icon may look a touch heavier on the phone than on the Mac. Check it on the device.

### 1.4 Crispness at 1x and 2x

- The atlas holds the icon at twice its device size, and the sprite is drawn at half the tile's size (`window.rs:5017-5030`) through a linear sampler (`shaders.metal:666-667`; `wgpu_renderer.rs:1240-1241`). At exactly 2:1 that samples the corner four texels share, so in effect it's a **2×2 box filter**: four samples per pixel of anti-aliasing.
- To see what that gives, I ran the same pipeline outside pile. Each candidate went through resvg (`resvg_py` 0.5.0; gpui uses resvg 0.46) at twice the device size, then a 2×2 average, then the tint, at 1x and 2x:

![What gpui draws for a 16 pt icon, light](icons/crisp-light.png)

- **On a Retina screen (every Mac pile runs on, every iPhone), every set is crisp.** A 1 pt line is two device pixels wide, so it lands on whole pixels wherever it sits on a half-point grid.
- **On a 1x external display,** sets drawn on a 24-unit grid and shown at 16 pt (Lucide, Tabler, Heroicons) are scaled by ⅔. Their lines fall between pixels and come out grey and soft.
  - Phosphor's 256-unit grid divides by 16, so its 16 pt lines land on pixels and it is the crispest bought set at 1x.
  - The set drawn for pile (§2) is crisper still, because its lines sit on half-points by design.
- pile's text has the same softness at 1x, so the icons don't stand out from it. Dark: [`icons/crisp-dark.png`](icons/crisp-dark.png).

### 1.5 Assets in pile today: none, and the iPhone can't take any

- **pile registers no `AssetSource`.**
  - `main.rs:69` takes `gpui_kit::application()`, which is `Application::with_platform(..)` (`gpui-pre-platform-0.3.9/src/gpui_platform.rs:13-21`).
  - That installs `Arc::new(())` as the asset source (`gpui-pre-0.3.9/src/app.rs:179-185`), whose `load` returns `None` (`assets.rs:21-29`).
  - So `svg().path("icons/share.svg")` would draw **nothing, without an error**: `render_alpha_mask` returns `Ok(None)` (`svg_renderer.rs:255-261`).
- **The Mac could register one.** `Application::with_assets` (`app.rs:203-210`) chained onto `main.rs:69` would do it.
- **The iPhone can't.** `gpui-mobile` builds the `Application` itself (`vendor/gpui-mobile/src/ios/ffi.rs:567`, `Application::with_platform(platform).run_embedded(..)`) and gives the app only `&mut App`. Android has `start_with_assets` for exactly this reason (`vendor/gpui-mobile/src/android/host.rs:280-295`: "anything resolved through the asset source (icons, SVGs) would silently come back empty"). iOS has no equivalent, so a path-based icon there needs a new vendor patch.
- **Render tests run with `NoAssets`** (`crates/pile/tests/peek_renders.rs:22-30, 53-57`, and the other `*_renders.rs`). Path-based icons would be blank in them too.
- **`gpui-kit-assets` already ships Lucide** (1.43.0, 1,830 SVGs, `gpui-kit-assets-0.7.3/README.md`; its own measurement: 10 extra icons cost about 19 KB of binary). pile turns it off with `default-features = false` (`Cargo.toml:20`). Taking it back would bring an `AssetSource` and its iOS problem along with it, for the sake of seven files.

**Conclusion:** pile's icons should be static bytes handed straight to `paint_svg`.
- `svg().data(bytes)` does that, but on **every frame** it SipHashes the bytes, `format!`s a key and copies the bytes into a new `Arc` (`svg.rs:53-62`). That allocation is avoidable.
- A 40-line pile element that passes `SharedString::new_static("icon:share")` and `Some(BYTES)` to `paint_svg` costs only the atlas lookup (§5.2).

## 2. Icon sets judged

The candidates, each set's dozen at 16 pt in the title bar's rest colour, with pile's text beside them for weight:

![The candidate sets, light and dark](icons/sets.png)

| Set | Licence | Grid, stroke at 16 pt | Fits pile's look | The 12 we'd ship (minified) | Gaps | Verdict |
|---|---|---|---|---|---|---|
| **Lucide** 1.66.0 | ISC; Feather-derived icons (the chevrons among them) MIT (`gpui-kit-assets-0.7.3/LICENSE-LUCIDE`) | 24, stroke 2 → 1.33 pt; **stroke is an attribute, so we ship 1.5 → 1 pt** | Round caps and joins sit well with Iosevka's soft terminals. At 1.5 its weight matches 12 pt Iosevka (the title bar's text). Geometric, unfussy. | 3.2 KB (12 files) | None for us; 1,900+ icons (2,292 files with aliases in `lucide-static`) for later | **Recommend** |
| Tabler 3.50.0 | MIT | 24, stroke 2, adjustable | Close to Lucide, a little more mechanical. Its `share-2` is the same box and arrow. | 3.3 KB | `pencil-plus` is fussy; otherwise full | Good second |
| Phosphor 2.1.1 (Regular / Light) | MIT | 256 = 16 × 16: **pixel-aligned at 16 pt** (§1.4). Regular 1 pt, Light 0.75 pt. Filled outlines, so the weight is fixed per style. | Regular is the right weight. Light is too thin dimmed (it disappears in dark). Its shapes are a little rounder and friendlier. | Regular 3.7 KB, Light 4.3 KB | `image` is busy at 16 pt | Close second. Pick it if 1x crispness matters more than a tunable stroke |
| Heroicons 2.2.0 | MIT | 24, stroke 1.5 → 1 pt; drawn for 24 pt (the 16 pt "micro" set is solid only) | Heavier corners. Its `document-text` reads blotchy at 16 pt. | 4.3 KB | **No sidebar icon** (`view-columns` is three panes); 324 icons in all | No |
| **SF Symbols** | Apple's: "system-provided images … licensed to You solely for the purpose of developing Applications for Apple-branded products" ([Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf), quoted in [this thread](https://news.ycombinator.com/item?id=26484456); [SF Symbols](https://developer.apple.com/sf-symbols/)) | n/a | The Mac's own look | n/a | See below | **No** |
| Drawn for pile | Ours | **16 grid, 1 pt, lines on half-points: crispest at 1x** | Can be tuned exactly | 3.1 KB | Every future icon has to be drawn too, and kept consistent | No for now. Our seven ought to sit inside a family we didn't draw. |

**SF Symbols.** GPUI can't draw them as pile needs:
- There is no symbol API in GPUI's Mac or iPhone platforms. `NSImage`, `systemSymbolName` and `UIImage` aren't used in `vendor/gpui-pre-macos/src`, `gpui-pre-apple-0.3.9/src` or `vendor/gpui-mobile/src/ios`.
- The only way in would be through Objective-C:
  1. render the symbol into a bitmap;
  2. hand it to `Window::paint_image`, which takes a full-colour `RenderImage` and **no tint** (`window.rs:5053-5061`).
- So each colour, and every step of a fade, would need its own bitmap, or two images cross-faded.
- The licence limits the symbols to apps on Apple platforms. A Windows or Linux pile would then need a second icon set that looks different. Exporting them as SVGs into an Apache-2.0 repository (`Cargo.toml:11`) for every platform isn't allowed.

**Why Lucide over Phosphor:**
1. Its stroke is a number we choose, so the icons can follow the type (1 pt with 12 pt Iosevka now, heavier if the chrome ever grows).
2. It's the set the GPUI ecosystem already uses (`gpui-kit-assets`, so Zed-style apps and gpui-kit examples), so later icons won't be a mismatch.
3. Its 1x softness is shared with every 24-grid set, and doesn't show on Retina.

Ship it with `stroke-width="1.5"` written into the files.

## 3. Where icons belong

The rule, from Sahil's taste and the controls pile already has:
- an icon is **muted at rest** and comes up to ink under the pointer with the week strip's fade (`fade.rs:9-14`, `nav.rs:94-99`);
- it gets the faint tint behind it under the pointer;
- it is **faint and dead** when it can't act;
- it is **there only where it can act**;
- it **names itself and its key** in a tooltip (`nav.rs:74-77, 101-108`, `KeyTip` at `:151-173`).

An icon is added only for something **reached often** that has **no visible way in**.

### 3.1 Every menu item, judged

From `crates/pile/src/lib.rs:486-571`, with keys from `:155-235`:

| Menu → item | Key | Other ways in | Icon? |
|---|---|---|---|
| pile → Settings… | ⌘, | iPhone: the panel's bottom row (`sidebar.rs:648-668`) | No. Rare, and it already has a key and a row. |
| pile → Vim Keys, Backup Folder…, Back Up Now, Quit | ⌘Q only | — | No. Rare. |
| File → New Note | ⌘N, Vim `Space n` | Picker "New note …" | No. Writing starts in the day, and the key is taught in onboarding. |
| File → Open… | ⌘O | Finder, Dock | No |
| File → Rename… | **none** | — | No icon. It's rare. Worth a key or a right-click on the tree later. |
| **File → Share…** | **none** | **None at all.** `ShareNote` is dispatched only from this menu (`lib.rs:92-94, 264, 269-283`). On the iPhone, with no menu bar, the sheet that `share_sheet.rs:393` lays out for a phone can't be opened. | **Yes**, at the title bar's right on both platforms, notes only |
| File → Move to Trash | none | — | No. Destructive things don't belong one click from the page. Later: the tree's right-click. |
| File → Close Window | ⌘W | window button | No |
| Edit → Undo … Select All, Find …, Highlight, Open Link | standard keys | right-click menu has Cut/Copy/Paste, Highlight, Open Link (`pad/context.rs:38-81`) | No |
| Go → Open a File… / Search Text… | ⌘P / ⌘⇧F | iPhone: pull down (`touch.rs:4-6`) | No on the Mac (the key is the habit). On the iPhone pull-down stays the way in. A search glyph in the phone bar is a possible later addition, not v1. |
| Go → Today | ⌘T | week strip; "Today →" when it matters (`pad/day.rs:170-195`) | No |
| **Go → Back / Forward** | ⌘[ ⌘] | title bar ‹ › (`nav.rs`), mouse buttons, swipes | Already buttons. **Draw them as icons** so they match the new ones; their text glyphs depend on the font. |
| Go → Previous / Next Day | ⌥⌘[ ⌥⌘] | week strip | No |
| Go → Page History… | ⌘⇧H | right-click menu (`context.rs:82-85`) | No. Not menu-only. |
| Go → Ask About Selection | ⌘L | right-click with a selection (`context.rs:78-81`) | No |
| **View → Sidebar** | ⌘⇧L | **nothing visible** on the Mac; a swipe on the iPhone | **Yes**, at the title bar's left (as `ui-placement.md` §2 already recommended) |
| View → Files / Outline / Threads | ⌃⌘1-3 | the tabs | No |
| View → Bigger / Smaller / Actual Size, Source / Focus / Typewriter / Line Numbers, Image Previews, Private Mode | keys for most | — | No. Settings of the reading, not frequent actions. |
| Help → Keyboard Shortcuts | — | — | No |

### 3.2 The title bar on the Mac

![Title bar, light](icons/titlebar-light.png)

Dark: [`icons/titlebar-dark.png`](icons/titlebar-dark.png).

- **Left, after the window buttons:**
  - **sidebar**, then a 6 pt gap, then **‹ ›** as Lucide chevrons;
  - all 22 pt squares (`nav.rs:25`) holding 16 pt glyphs;
  - the cluster starts where back starts today (`nav.rs:46-49`: 16 + 60 + 10 = 86 pt);
  - `room_beside` (`nav.rs:53-55`) grows by one button and the gap, so the centred title and the week strip keep clear (frame 4).
- **The sidebar button** follows `ui-placement.md` §2.4:
  - muted, and ink under the pointer;
  - **ink while the sidebar shows** (frame 5);
  - a click runs `ToggleSidebar`.
- **Right, at `space.chrome` from the edge** (`windows.rs:80-85`): **Share**.
  - **Shown only on a note pile would share.** It's absent on day pages and their stems (`share.rs:171-174`, where `Pad::share_note` only says the day line, `pad.rs:2133-2137`) and when there's no file. A dead icon on every day page would be noise, since that's where most writing happens.
  - When "Today →" (`day.rs:170-195`) or a failed save shows, they sit to its left, so Share doesn't move.
  - **Once the note is shared,** a 5 pt accent dot sits on its corner (frame 3). It reads as "this page is public", which matters for a journal.
  - The flag is read when the note opens and after Share/Unshare (`share::Registry`, `share.rs:63-72`). **It is never read per frame,** because `Registry::load` reads a file.
- Nothing else goes in the title bar.

**Tooltips and accessibility labels.** GPUI 0.3.9 has `role`, `aria_label`, `aria_keyshortcuts` and `aria_toggled` on any stateful element (`gpui-pre-0.3.9/src/elements/div.rs:1310-1355, 1406`; `Role` and `Toggled` re-exported at `gpui.rs:97-99`). The ‹ › buttons have none today (`nav.rs:85-126`).

| Button | Tooltip (`KeyTip`) | `aria_label` | `aria_keyshortcuts` | Notes |
|---|---|---|---|---|
| Sidebar | "Show Sidebar  ⌘⇧L" / "Hide Sidebar  ⌘⇧L" | "Show Sidebar" / "Hide Sidebar" | "Command+Shift+L" | `role(Role::Button)`, `aria_toggled(Toggled::True/False)` |
| Back | "Back  ⌘[" (as now) | "Back" | "Command+BracketLeft" | dead, and labelled so, when there's no history |
| Forward | "Forward  ⌘]" (as now) | "Forward" | "Command+BracketRight" | same |
| Share | "Share…", or "Shared · Share…" once public | "Share", or "Share (shared)" | — (no key; see decision 3) | the `…` because it opens a sheet |

The iPhone has no screen-reader path today. `gpui-mobile` wires AccessKit only on Android (`vendor/gpui-mobile/src/android/accesskit_adapter.rs`; nothing under `src/ios`). Set the labels anyway: they cost nothing and the Mac reads them.

### 3.3 The file tree

![File tree, light: A today, B icons everywhere, C recommended, D chevrons only](icons/tree-light.png)

Dark: [`icons/tree-dark.png`](icons/tree-dark.png).

- **A, today** (`sidebar.rs:497-528`):
  - names in muted, folders ending in `/`, 12 pt indent;
  - the current file in ink, medium weight;
  - newest-first in `days/` (`sidebar.rs:287-290`) puts `2026-10-29.work.md` *above* its day.
- **B, an icon on every row** (folder open/closed, day page, stem, image, file): that's Finder or VS Code.
  - In a 240 pt monospace column it doubles the marks on every row.
  - In Sahil's pile it would repeat one calendar glyph down 636 rows of `days/` (`ui-placement.md` §3.3). That's decoration, not information, and not calm.
- **C, recommended:**
  - a faint disclosure chevron on what opens (folders, and a day that has stems);
  - a faint icon only on files that **aren't pages** (`garden.png`, `receipt.pdf`), in the same gutter, so every name stays aligned;
  - pages stay bare;
  - folders keep their `/`, so a folder never reads as a page with stems.
- What C gives:
  - the chevron shows open/closed state and is a click target;
  - the non-page icon warns that this row opens a viewer, not the page editor (`pad.rs:2879-2886`, `is_markdown`).
- **D, chevrons only,** is nearly as good. The extension already says `.png`. Choose D if C's two kinds of glyph in one gutter feel like one too many.
- **"Trees": stems under their day.**
  - B, C and D also nest stems under their day page, named by their stem part (`.work`, then its own `.agenda`), with the rule `week.rs:115-136` already uses (`note_of`, `order`).
  - That's structure computed from names (PLAN-stems S-I3), and it fixes A's stems-above-their-day order.
  - It's a change to `Sidebar::push_rows` independent of icons, so it's decision 5.

### 3.4 The sidebar tabs

- **Keep the words.** "Files · Outline · Threads" in 12 pt Iosevka fits 240 pt (`sidebar.rs:616-628`), and each word says exactly what it does.
- Icons for Outline (a list?) and Threads (a speech bubble?) would need learning, and could pass for buttons.
- The iPhone panel's tabs are already 44 pt words (`sidebar.rs:432-434`).
- If a fourth tab arrives (the Connections tab in `heptabase/method.md` §3), words still fit.

### 3.5 The iPhone's top bar

![iPhone top bar: day page, note, dark, shared note pressed](icons/phone.png)

- **Today:** pile's own title bar (`windows.rs:54-86`) with no buttons. Touch mode sets `beside` to 0 (`pad.rs:2773-2777`), and `render_nav` returns `None` (`nav.rs:66-68`).
- **Add:**
  - the **sidebar** button at the left, which shows the panel the edge swipe brings out (`touch.rs:4-6`);
  - **Share** at the right, on notes only.
- **Size and state:**
  - each is a 44 pt target (`touch::ROW`, `touch.rs:37`) with an 18 pt glyph;
  - muted, because there's no pointer to brighten them, and tinted while pressed.
- **The title** keeps clear of both. The day page keeps the date: the week strip stays Mac-only (`week.rs:8-11`).
- No back/forward on the phone (no room, and the edge swipe belongs to the panel).

### 3.6 The smallest set

Seven Lucide files, **1,684 bytes** minified at stroke 1.5:

| File | For |
|---|---|
| `panel-left` | the sidebar |
| `chevron-left`, `chevron-right` | back, forward, and the tree's closed disclosure |
| `chevron-down` | the tree's open disclosure |
| `share` | Share |
| `image`, `file` | the tree's non-page files |

Nothing else until a real need shows up.

## 4. Mockups

They're in pile's tokens: `style.rs:173-199` for colours, `:204-221` for sizes, the 40 pt title bar, window buttons at (16, 13), 12 pt Iosevka chrome. Rendered in Chromium at 2x from static HTML served locally. The crispness sheets aren't Chromium: they come from the same resvg pipeline as GPUI (§1.4).

| File | What it shows | Source |
|---|---|---|
| `icons/sets.png` | Six sets and the hand-drawn one, 16 icons each, light and dark | `icons/sets.html` |
| `icons/crisp-light.png`, `crisp-dark.png` | What GPUI draws at 1x and 2x, magnified | made with resvg + a 2×2 average, as §1.4 describes |
| `icons/titlebar-light.png`, `titlebar-dark.png` | Five frames: a note at rest, Share under the pointer with its tooltip, a shared note, a day page with the sidebar tooltip, the sidebar open | `icons/titlebar-{light,dark}.html` |
| `icons/tree-light.png`, `tree-dark.png` | Files tab A/B/C/D | `icons/tree-{light,dark}.html` |
| `icons/phone.png` | iPhone top bar, four states | `icons/phone.html` |

## 5. Implementation plan

### 5.1 Files to touch

| File | Change |
|---|---|
| `crates/pile/assets/icons/*.svg` (new) | The seven Lucide SVGs, minified, `stroke-width="1.5"`. A header comment names Lucide's version. |
| `crates/pile/assets/icons/LICENSE` (new) | Lucide's ISC notice plus Feather's MIT notice: the chevrons are Feather-derived (`LICENSE-LUCIDE`). |
| `crates/pile/src/icon.rs` (new) | `pub enum Icon { Sidebar, Back, Forward, Share, Closed, Open, Image, File }`. `const fn key(self) -> SharedString` (`SharedString::new_static("icon:share")`). `const fn bytes(self) -> &'static [u8]` (`include_bytes!`). `pub fn icon(icon, size, colour) -> IconElement`, an `Element` that lays out as a fixed square and in `paint` calls `window.paint_svg(bounds, icon.key(), Some(icon.bytes()), TransformationMatrix::unit(), colour, cx)`. No `Interactivity`, no allocation. |
| `crates/pile/src/pad/nav.rs` | Replace the `‹` `›` text with `icon(Icon::Back/Forward, 16, ..)`, coloured by the same `mix(p.muted, p.ink, level)` / `p.faint.opacity(0.6)`. Add the sidebar button as a third control: `fades: [Fade; 3]`, tooltip by state, `ToggleSidebar` on click, ink while the sidebar is open. Grow `room_beside`. Add `role` / `aria_*` (§3.2). In touch mode render only the sidebar button, 44 pt. |
| `crates/pile/src/pad.rs` (`titlebar`, `:2767-2802`) | Add Share to `trailing` after the indicator and "Today →", only when `share::is_journal` is false and there's a path. A `shared: bool` on `Pad`, set on open and on Share/Unshare. Touch mode: keep the title clear of the two buttons instead of `beside = 0`. |
| `crates/pile/src/sidebar.rs` (`:497-528`) | The disclosure gutter (`Icon::Closed/Open` from `self.expanded`; a click on it toggles without opening), and `Icon::Image` / `Icon::File` on non-Markdown files (`pad.rs:2879` has `is_markdown`). Rows keep `crate::private::shown`. Nesting stems is a separate change if chosen. |
| `crates/pile/src/lib.rs` | `mod icon;`. Optionally View → "Show Sidebar" / "Hide Sidebar" by state, as `ui-placement.md` §2.4 suggests. |
| Docs | `PLAN-v0-core-flows.md` title-bar bullets (`:128-160`), `heptabase/look.md` for the new controls, and a line in `vendor/README.md` only if a vendor patch is ever taken (none needed). |

### 5.2 Bundling: `include_bytes!` into `paint_svg`, not an `AssetSource`

|  | `svg().path()` + `AssetSource` | `svg().data(bytes)` | **pile's `Icon` element → `paint_svg` (recommended)** |
|---|---|---|---|
| Mac | `.with_assets(..)` on `main.rs:69` | works | works |
| iPhone | needs a `gpui-mobile` patch (§1.5) | works | works |
| Render tests (`NoAssets`) | blank unless tests switch sources | works | works |
| Per frame, warm | the `Svg` element's `Interactivity` + atlas lookup | **hash + `format!` + `Arc` copy** + lookup (`svg.rs:53-62`) | atlas lookup only |
| Code | ~20 lines + vendor patch | 0 | ~40 lines |

### 5.3 Keeping the title bar's cost flat

The title bar is laid out and painted every frame (`pad.rs:2785-2786`), on every keystroke, so:
1. **Static everything.** `&'static str` keys and tooltip texts, `include_bytes!` data, a `Copy` element. No `format!` and no `SharedString::from(String)` in `render`.
2. **Read state on change, not per frame.** Read the shared flag and "is a day page" when the shown note changes. The share registry is a file read.
3. **Frames only while fading.** Keep the `request_animation_frame` gating that `nav.rs:123-126` uses. At rest nothing repaints, and `back_forward.rs`'s `still()` check covers that.
4. **Absent rather than empty.** Don't build a button that isn't shown: no Share on days, no tree icon for pages. Don't add a wrapper row when there's nothing in it (`pad.rs:2785-2797` already does that for "Today →").
5. **What it adds per frame:** two button `div`s and two icon elements, with their hover, click and tooltip closures. The existing chevrons already pay for the same closures.

   If measurements show the bar matters, the next step is to move it into its own `Entity` rendered with `AnyView::cached` (`gpui-pre-0.3.9/src/view.rs:46, 250`): GPUI replays its last paint until it's notified. That costs some plumbing (back/forward stacks, the week, the save state would have to notify it), so measure first.
6. **Measure with what exists.** After the change, run `scripts/bench.sh --pile` with keystroke-to-frame p50/p99 on the same machine and pile, against before (`docs/research/benchmarking.md`). No change should show.

### 5.4 Tests

- **`crates/pile/src/icon.rs` unit tests.** Each icon's bytes:
  - parse with `SvgRenderer::parse_svg` (`svg_renderer.rs:190-192`; `App::svg_renderer`, `app.rs:1972`);
  - have no `<text>`, so no font database is ever loaded;
  - stay under 400 bytes each.

  `key()`s are unique.
- **`crates/pile/tests/back_forward.rs`:**
  - `the_week_strip_keeps_clear_of_the_buttons` (`:242-275`) with three buttons;
  - the sidebar button toggles the sidebar like ⌘⇧L, and lights up and settles like back does (`a_button_lights_up_under_the_pointer_over_a_moment`);
  - `still()` holds at rest.
- **`crates/pile/tests/share.rs`:**
  - no `share-button` on a day page or a stem (`debug_bounds(..).is_none()`);
  - present on a note;
  - a click opens the share sheet;
  - after sharing, the shared state is set; after unsharing, cleared.
- **`crates/pile/tests/sidebar.rs`:**
  - a folder row's disclosure toggles it and keeps the selection;
  - an image row is marked as an image;
  - a page row has no icon;
  - Private Mode is unchanged.
- **`crates/pile/tests/touch.rs` and XCUITest** (`crates/pile-ios/ios/UITests/PileUITests.swift`, which taps by coordinate, `:119, 229`):
  - tapping the top bar's left opens the panel;
  - tapping its right on a note opens the share sheet.
- **A render test** like `peek_renders.rs`: Metal, headless, `NoAssets`, so it also proves icons don't depend on an asset source. Under `ICON_RENDERS=1` it writes the title bar and tree in light and dark to `target/icon-renders/`. Check by eye on the Mac, and on the phone for the wgpu gamma difference (§1.3).

## 6. Decisions for Sahil

1. **Set:** Lucide at stroke 1.5 (recommended), or Phosphor Regular (crisper on a 1x monitor, fixed weight).
2. **Share on day pages:** hidden (recommended), or shown faint and dead.
3. **A key for Share:** none (recommended: rare, and the sheet asks before anything goes public), or one such as ⌥⌘S.
4. **Tree:** C, chevrons plus icons on non-page files (recommended), or D, chevrons only.
5. **Stems under their day in the tree:** yes (the "trees" frame), or keep files flat as on disk.
6. **The shared dot on Share:** yes (recommended), or say "shared" only in the tooltip.
7. **iPhone:** both buttons (recommended), or the sidebar button only.

## Sources (outside, checked 2026-10-31)

- Lucide `lucide-static` 1.66.0, ISC, [lucide.dev](https://lucide.dev); its Feather-derived icons are MIT (`gpui-kit-assets-0.7.3/LICENSE-LUCIDE`).
- Phosphor `@phosphor-icons/core` 2.1.1, MIT, [phosphor-icons/core](https://github.com/phosphor-icons/core).
- Tabler `@tabler/icons` 3.50.0, MIT, [tabler.io/icons](https://tabler.io/icons).
- Heroicons 2.2.0, MIT, [tailwindlabs/heroicons](https://github.com/tailwindlabs/heroicons).

  Versions, licences and counts were read from each package's `package.json` and file listing on unpkg. SVGs were fetched from unpkg for the sheets.
- SF Symbols terms: [developer.apple.com/sf-symbols](https://developer.apple.com/sf-symbols/), [Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf). The "System-Provided Images" clause is quoted in [HN 26484456](https://news.ycombinator.com/item?id=26484456). Apple's forum thread ([706089](https://developer.apple.com/forums/thread/706089)) was behind a bot check.
