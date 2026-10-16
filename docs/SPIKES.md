# Spikes and measurements

Answers to the M0 spikes (`PLAN-v0-core-flows.md` §10) and the perf baseline, with how each was measured.
Re-measure with `scripts/bench.sh [--launch [N]]`. `bench/budgets.json` holds tripwires (rough ceilings set before
anything was measured); this file holds the measured baseline. How other projects measure, and what pile copies,
is in `research/benchmarking.md`.

All numbers: M-series Mac, macOS 27.0, 60 Hz display, release build, 2026-10-09.

## What "launch" and "typing" mean here

- **Launch to typing**: from asking Launch Services to open `pile.app` (`open`, as a click on the Dock icon or in
  Finder does) until the window is key, the caret is in the page, a keystroke has gone through the window's real
  input path into the page, and the frame showing it has been painted. Split at the kernel starting the process
  (`proc_pidinfo` start time): **open → exec** is Launch Services, **exec → typing** is pile, GPUI and AppKit.
- **Keystroke to painted**: a keystroke dispatched through the real input path → the frame showing it painted
  (monotonic clock), typed 30 times at 120 ms intervals after launch settles. "Painted" is the end of GPUI's draw,
  before the drawable is presented; the display adds up to one more refresh. GPUI's own input → present histogram
  (`--features profiler`) only counts keys that arrive from the system, so it stays empty for the bench's
  synthetic keys; it's useful while using a profiler build by hand.
- Neither includes the keyboard (8–22 ms) or the panel; only a camera measures that (`research/benchmarking.md` §5).

## Baseline (2026-10-09, empty pile)

| Measurement | Value | Tripwire | Notes |
|---|---|---|---|
| Binary size | 10.7–11.2 MB | 20 MB | stripped, LTO, precompiled shaders included. Was 7.0 MB before Ask: the agent and HTTP with macOS's TLS add ~1.5 MB (bundled rustls added ~2.2 MB), gpui-base's markdown `TextView` for answers ~2.7 MB (it brings `markdown` and `html5ever`) |
| **Launch to typing** (open → typing), p50 | **224 ms** (p90 264, min 196) | 300 ms | 20 launches of `pile.app` after 2 warm-ups; open → exec 40 ms, exec → typing 181 ms (p90 220) |
| Keystroke → painted | p50 9.4 ms, p95 17.2, p99 17.9, max 18.3 | 16 ms (p99): **over** | 600 samples, focused, 60 Hz. A frame is drawn on the next display-link tick, so the wait is 0–16.7 ms plus ~1 ms of work: p99 can't get under ~17 ms at 60 Hz without drawing outside the tick. The tripwire was set before this was understood; see below |
| Idle CPU, window open | 0.5 % (p50 of 20) | 0.5 % | 5 s sample, 2 s after launch settles. 0.3 % in an earlier 3-run sample; noisy at this size |
| Idle memory (physical footprint) | 41.6 MB (p50 of 20) | 150 MB | ~36 MB before Ask; was ~88 MB while GPUI compiled its shaders at runtime |
| Keystroke → frame, headless, 25 KB styled page | p50 1.0 ms, p99 2.2 ms | — | CPU layout + paint only; ~250-keystroke replayed session with correctness checks |
| Edit-log record (one 100 ms batch) | p99 61 µs | 1 ms | on the writer thread, not the UI thread |
| Save (atomic write + `F_FULLFSYNC`) | p50 12 ms | 15 ms | on the writer thread |
| Reopen a page with 5,000 logged edits | 4 ms | 100 ms | hash checks at run boundaries |

**Keystroke tripwire.** 16 ms at p99 is below what a 60 Hz display allows for "painted" (the frame waits for the
next tick). The honest bar is "within the next frame": ~1 ms of work + ≤ 16.7 ms. Changing the tripwire is your
call; it's left at 16 ms and reported as over.

**Retracted:** the earlier "keystroke → frame 36 ms" was measured on an unfocused window. GPUI limits inactive
windows to ~30 fps (`FrameRateLimit::Inactive`), so it measured the throttle, not pile.

## Re-measured 2026-10-13: the journal, one note, a session

After the font, Vim, picker and search work, on a copy of the real journal (616 day pages, 17 MB; Vim off in the
copy so the probe types). `scripts/bench.sh --launch N --pile DIR [--open FILE]` runs these.

| Measurement | 2026-10-13 | 2026-10-09 |
|---|---|---|
| Binary size | 11.8 MB | 10.7–11.2 MB |
| Edit-log record p99 / save p50 / reopen 5k edits | 78 µs / 11.0 ms / 5.3 ms | 61 µs / 12 ms / 4 ms |
| Keystroke → frame, headless 25 KB page | p50 0.7, p99 1.1 ms | p50 1.0, p99 2.2 ms |
| First render, headless 25 KB page | 42 ms | — |

**Launch to typing**, 12 launches each after 2 warm-ups, the two kinds alternated launch by launch (runs done one
after the other differed by 60 ms between batches, so only alternated runs compare):

| Launch | Open → typing p50 (p90) | Idle CPU | Idle footprint | Keystroke → painted p99 |
|---|---|---|---|---|
| The journal, today's page | **262 ms** (278) | 0.5 % | 39.5 MB | 16.3 ms |
| One note, 2.4 KB (p90 of day pages is 2.3 KB) | **311 ms** (337) | 0.5 % | 46.8 MB | 17.3 ms |
| One note, 104 KB (the largest day page; own batch) | 492 ms (561) | 0.6 % | 51.9 MB | 17.5 ms |

- The journal on its own, 20 launches in one batch: 216 ms p50 (p90 231), idle 0.7 % CPU, 49.7 MB.
- A single note costs ~50 ms more than the journal: ~22 ms before `main` (exec → main 44 vs 22 ms, every launch:
  Launch Services handing over a document; not pile's code) and ~16 ms in pile, which opens today's page first
  and then the note (page → first draw 24 vs 8 ms).
- The 104 KB note spends 187 ms between "page" and the first draw, in loading it: opening it with its history
  25 ms, the markdown parse 0.35 ms; the rest is the vendored editor taking in the text, which recomputes soft wrap
  for every line (`update_all` over the whole text) [inferred from the code, not profiled]. It scales with the
  file: the headless 25 KB page takes 42 ms.

**Memory through a session** (physical footprint, the journal copy, one window):

| Step | Footprint |
|---|---|
| Launched on today's page | 40 MB |
| Files picker open (616 days listed) | 94 MB |
| Text search "the" (500 hits) | 95 MB |
| + the preview open | 97 MB |
| The 104 KB note open | 115 MB |
| + the sidebar | 115 MB |
| Back on today, 5 s later | 63 MB |

The jumps in this table are not the picker or the note: see the next section.

## Where the memory goes (2026-10-13, traced)

Measured with `footprint`, `vmmap`, `heap` and `malloc_history` (a symbolised `--profile profiling` build with
`MallocStackLogging=lite`), on a copy of the journal, in a 720×897 pt window (AeroSpace's tile).

**At rest (~50 MB):**

| What | Size | Scales with |
|---|---|---|
| Display buffers: the window's drawables (`IOSurface`) | 20 MB | window area: 41 MB at 1450×898 |
| Live heap | 10.5 MB | barely: 11.1 MB after a session with the picker, a search and a 104 KB note |
| — of which Rust: GPUI, pile, crates | 2.8 MB | GPUI's element arena is 2.1 MB of it, fixed per window |
| — of which macOS frameworks (CoreFoundation, ObjC runtime, Metal, fonts, Security, ICU) | 7.6 MB | fixed |
| GPU buffers the CPU sees (`IOAccelerator`): instance buffers, glyph atlas | 4.4 MB | what's on screen |
| Binary and framework data (`__DATA*`, `__AUTH`), malloc metadata, page tables, stacks | ~9 MB | fixed |

GPUI's own Metal allocations (`MTLDevice.currentAllocatedSize`) are 36 MiB in this window and 66 MiB at 1450×898,
but at rest the driver marks its private textures reclaimable, so they aren't counted.

**While drawing (+49 MB):** any frame (typing a line, a selection, the picker) brings ~49 MB of GPU-owned memory
(`Owned physical footprint (unmapped) (graphics)`) into the footprint; ~5 s after the last frame it's reclaimable
again. It is the same 49 MB at 720×897 and 1450×898, and Metal's count of GPUI's allocations doesn't change when it
appears, so it isn't GPUI's textures. [Inferred: the GPU driver's working memory for an app that's drawing.] Ruled
out by experiment (a patched renderer, since reverted): the path textures' 4× MSAA copy (49 MB with 4 samples and
with 1; it's memoryless on Apple GPUs as intended), the path textures themselves (typing draws no paths; the only
path in a session was the selection), and the drawable count (49 MB with 2 or 3).

**Per window:** each window has its own display buffers (two window-sized surfaces) and element arena (~2 MB).

So the earlier "picker +54 MB" was drawing, not the picker; pile's own heap is ~3 MB, and what grows with use is
what's on screen, not what's in the journal.


## Where launch time goes

Per-phase p50 (p90) from 20 launches of `pile.app` through Launch Services, after 2 warm-ups
(`scripts/bench.sh --launch 20`, 2026-10-09). Attribution inside phases from an earlier sampling profile of the bare
binary (samply, 10 kHz, main thread).

| Phase | p50 (p90) | Whose | What happens (from the profile) |
|---|---|---|---|
| open → exec | 40 (52) ms | macOS | Launch Services finds the bundle, checks its signature, starts the process |
| exec → `main` | 19 (21) ms | macOS | dyld loads the binary and frameworks (5 ms for the bare binary) |
| `main` → platform | 62 (70) ms | GPUI | `MacKeyboardLayout::new` (HIToolbox, ~13 ms), power observers (~8 ms), NSApplication setup, text system |
| platform → launched | 34 (40) ms | macOS | AppKit finishes launching; 12 ms for the bare binary, the rest is being a bundled app (registration, state restoration) `[INFERENCE]` |
| launched → init | 0.2 ms | pile + GPUI | base init and style; the menu bar (~10 ms) now waits for the first frame |
| init → window | 38 (44) ms | GPUI + macOS | `NSWindow` creation and first layout in AppKit, Metal device and layer |
| window → page | 9 (11) ms | pile | editor entity, open today's page, edit log recovery check |
| page → first frame | 12 (17) ms | GPUI | first draw and present |
| first frame → focused | 0 ms | macOS | the app asks to come forward before the window is built, so it's key by the first frame |
| focused → keystroke painted | 44 (60) ms | macOS + GPUI | one keystroke, then its frame: while macOS finishes activating the app, GPUI presents in step with AppKit's transaction and the frame waits |

Ours (pile code) is about 10 ms of ~180 from exec. The rest is GPUI's platform setup and AppKit launching and
activating the app.

### What can be done, in order of expected gain

| Idea | Expected gain | Risk | Status |
|---|---|---|---|
| Activate the app **before** creating the window, so becoming key overlaps window setup | up to ~45 ms | low | applied (`55190fb`): the window is key at the first frame, but the ~45 ms moved to the first keystroke's frame (above). No net gain measured |
| Set the menu bar **after** the first frame | ~10 ms | low | applied (`55190fb`): launched → init 13 → 0.2 ms |
| Find what holds the first frame after activation (Instruments App Launch / `presentsWithTransaction` during activation) | up to ~40 ms | medium | next for launch |
| Keyboard layout lookup lazily, or off the main thread (GPUI patch) | ~13 ms | medium (vendor patch) | investigate |
| Power observers after first frame (GPUI patch) | ~8 ms | medium | investigate |
| Instruments App Launch template to confirm AppKit/window costs | — | — | with Xcode now |
| Present-time probe (`addPresentedHandler` on the drawable) to measure to the screen, not the paint | — | dev-only swizzle | later (`research/benchmarking.md` §7.1) |

## iPhone baseline (2026-10-17)

iPhone 13 (iPhone14,5, 60 Hz), iOS 27.0.1 beta, release build of `crates/pile-ios` on GPUI through `gpui-mobile`
(wgpu → Metal). Unplugged, thermal state nominal, Low Power Mode off, Auto-Lock off. `scripts/ios.sh bench 20
[--pile DIR]`: launches pile through `devicectl` with `PILE_BENCH=1` on a scratch pile in the app's Documents
(never the real one), the same probe as the Mac (a keystroke through the window's real input path, its frame
painted, 30 more keystrokes at 120 ms, 5 s idle), after the first launch after install and 2 warm-ups. Budgets:
`bench/budgets-ios.json` (the Mac's, with launch held to Apple's 400 ms).

| Measurement | Empty pile | 661 files, 25 KB page open | Budget | Mac (2026-10-09/13) |
|---|---|---|---|---|
| **Exec → typing**, p50 (p90) | **113 ms** (116) | **115 ms** (117) | 400 ms | 181 ms (220) from exec |
| First launch after installing a new build | 246 ms | — | — | — |
| Keystroke → painted | p50 4.5, p95 11.9, **p99 12.2**, max 14.9 ms | p50 4.8, p99 12.4, max 15.4 ms | 18 ms | p99 17.9 ms |
| Idle CPU (5 s) | 0.5 % | 0.6 % (over) | 0.5 % | 0.5 %; 0.7 % on the journal |
| Idle footprint | 42.9 MB | 53.6 MB | 150 MB | 41.6 MB; 49.7 MB on the journal |
| App binary | 16.8 MB | | | 11.8 MB (Mac binary) |

**Where the 113 ms goes** (p50 of the marks; the system's share from Instruments' App Launch template on one traced
launch, which ran slower under tracing):

| Phase | p50 | Whose | What happens |
|---|---|---|---|
| exec → UIKit hands pile its view | 48 ms | iOS | dyld and the system frameworks (~23 ms traced), static initialisers (~7), UIKit and the scene (~35) |
| → GPUI running (`launched`, `init`) | 5 ms | GPUI + pile | the platform, base init and style |
| init → window | 30 ms | GPUI + iOS | the Metal device and layer, the fonts (CoreText descriptors, ~10 ms), and wgpu's shaders: naga parses WGSL and Metal builds the library from source, found in its on-disk cache |
| → page | 19 ms | pile | the editor, today's page and its edit log |
| → first frame | 10 ms | GPUI | first draw |
| → keystroke handled and painted | ~1 ms | GPUI | the probe's keystroke is drawn in the same tick: no activation wait, unlike AppKit's ~44 ms. (The summary's `keystroke_handled → keystroke_painted` row, ~10 ms, is when the probe looks, at the start of the next frame, not when it painted) |

- **The 4 s seen earlier was a debug build on the simulator**, not the phone: optimised, on the device, pile takes
  typing about a tenth of a second after the process starts, quicker than on the Mac (no AppKit activation).
- **First launch after an install: 246 ms.** Metal's shader cache is empty for a new binary, so it compiles the
  shaders wgpu generates. Inferred from the cache hits in the warm trace; the Mac app ships precompiled shaders for
  the same reason, and wgpu can be given precompiled Metal libraries too.
- **Idle CPU on the big pile (0.6 %)** is the 25 KB page's autosave and log flush after the bench's keystrokes,
  landing in the idle sample (the Mac's journal run shows the same, 0.7 %).
- Not measured yet: a cold launch (after a reboot, nothing in the page cache), returning to the app from the
  background, energy over a writing session, and anything on screen beyond the page (picker, sidebar).

## S1: the editor for prose

- **Soft wrap with a proportional font**: works (680 px column, system font 17 px, line height 1.65).
- **Typing speed on a 25 KB page**: well inside budget; markdown styling (full reparse per change) costs ~0.1 ms.
- **Undo**: works and is logged as `src: undo`.
- **Caret**: gpui-base's caret blinked with no way to stop it; patched (`vendor/README.md`), now steady.
- **Still open**: IME and emoji through a real input method; `fade_out` for focus mode.

## Findings along the way

- Without full Xcode, gpui-kit compiles GPUI's ~1,900-line shader source at launch: ~310 ms on a machine's first
  launch, ~0.5 ms after macOS caches it, plus ~50 MB of memory. Now precompiled (needs Xcode's Metal toolchain:
  `xcodebuild -downloadComponent MetalToolchain`).
- `samply` could not profile pile while shaders compiled at runtime (the profiler's injection blocked
  `MTLCompilerService`); with precompiled shaders the obstacle is gone.
- Benchmarks hang on a locked screen (windows never become key). `bench.sh` checks first; `PILE_BENCH` launches
  exit after 30 s with a `timeout` record.
- The headless renderer (`HeadlessAppContext` + `current_headless_renderer`) gives real Metal screenshots without
  Screen Recording permission: `cargo run -p pile --example snapshot -- out.png "text"` (`PILE_APPEARANCE=dark`).
  Its executor runs on a simulated clock; the writer thread runs on real time, so tests settle it explicitly.
- `gpui-component 0.7.1` needed a crates.io index refresh (`cargo info gpui-component@0.7.1`) before
  `gpui-kit/test-support` resolved.
