# Spikes and measurements

Answers to the M0 spikes (`PLAN-v0-core-flows.md` §10) and the perf baseline, with how each was measured.
Re-measure with `scripts/bench.sh [--launch [N]]`. `bench/budgets.json` holds tripwires (rough ceilings set before
anything was measured); this file holds the measured baseline. How other projects measure, and what pile copies,
is in `research/benchmarking.md`.

All numbers: M-series Mac, macOS 27.0, 60 Hz display, release build, 2026-10-09.

## What "launch" and "typing" mean here

- **Launch to typing**: from the kernel starting the process (`proc_pidinfo` start time) until the window is key,
  the caret is in the page, a keystroke has gone through the window's real input path into the page, and the frame
  showing it has been painted. Measured with the window taking focus, as a real launch does.
- **Keystroke to painted**: a keystroke dispatched through the real input path → the frame showing it painted
  (monotonic clock), typed 30 times at 120 ms intervals after launch settles. "Painted" is the end of GPUI's draw,
  before the drawable is presented; the display adds up to one more refresh. GPUI's own histogram (built with
  `--features profiler`) reports input → present on the CPU side, the number Zed ships.
- Neither includes the keyboard (8–22 ms) or the panel; only a camera measures that (`research/benchmarking.md` §5).

## Baseline

| Measurement | Value | Tripwire | Notes |
|---|---|---|---|
| Binary size | 11.2 MB | 20 MB | stripped, LTO, precompiled shaders included. Was 7.0 MB before Ask: the agent and HTTP with macOS's TLS add ~1.5 MB (bundled rustls added ~2.2 MB), gpui-base's markdown `TextView` for answers ~2.7 MB (it brings `markdown` and `html5ever`) |
| **Launch to typing**, p50 | **~180–200 ms** | 300 ms | focused; 3 clean runs (167–207). A 20-run baseline is pending, see below |
| Keystroke → painted | p50 ~5–8 ms, p99 ~17 ms | 16 ms (p99) | focused, 60 Hz. Alternates ~1 ms and ~9 ms: the frame waits for the next display-link tick half the time |
| Idle CPU, window open | 0.3 % | 0.5 % | steady caret; was 0.5 % with the blinking caret repainting twice a second |
| Idle memory (physical footprint) | ~36 MB | 150 MB | was ~88 MB while GPUI compiled its shaders at runtime |
| Keystroke → frame, headless, 25 KB styled page | p50 1.0 ms, p99 2.2 ms | — | CPU layout + paint only; ~250-keystroke replayed session with correctness checks |
| Edit-log record (one 100 ms batch) | p99 61 µs | 1 ms | on the writer thread, not the UI thread |
| Save (atomic write + `F_FULLFSYNC`) | p50 12 ms | 15 ms | on the writer thread |
| Reopen a page with 5,000 logged edits | 4 ms | 100 ms | hash checks at run boundaries |

**Pending (needs an unlocked screen; the bench refuses to run otherwise):** `scripts/bench.sh --launch 20`. The
first attempt at 20 runs hung on a locked screen; the bench now fails closed and has a 30 s watchdog.

**Retracted:** the earlier "keystroke → frame 36 ms" was measured on an unfocused window. GPUI limits inactive
windows to ~30 fps (`FrameRateLimit::Inactive`), so it measured the throttle, not pile.

## Where launch time goes

Per-phase medians from 15 launches (window not yet taking focus, runtime-compiled shaders: the phases up to the first
frame are the same code), plus the focus phase from 3 focused runs. Attribution inside phases from a sampling profile
(samply, 10 kHz, main thread).

| Phase | p50 | Whose | What happens (from the profile) |
|---|---|---|---|
| exec → `main` | 5 ms | macOS | dyld loads the binary and frameworks |
| `main` → platform | 45 ms | GPUI | `MacKeyboardLayout::new` (HIToolbox, ~13 ms), power observers (~8 ms), NSApplication setup, text system |
| platform → launched | 12 ms | macOS | AppKit finishes launching (Apple Events, `didFinishLaunching`) |
| launched → init | 13 ms | pile + GPUI | gpui-base init, style; `set_menus` is **~10 ms** of it (NSMenu, loads a framework) |
| init → window | 33 ms | GPUI + macOS | `NSWindow` creation and first layout in AppKit (~24 ms), Metal device and layer |
| window → page | 8 ms | pile | editor entity, open today's page, edit log recovery check |
| page → first frame | 9 ms | GPUI | first draw and present |
| first frame → focused | ~45 ms | macOS | the window becoming key after `activate` |
| focused → keystroke painted | ~3–15 ms | pile + GPUI | one keystroke, then wait for the next frame |

Ours (pile code) is about 15 ms of ~190. The rest is GPUI's platform setup and macOS window/app activation.

### What can be done, in order of expected gain

| Idea | Expected gain | Risk | Status |
|---|---|---|---|
| Activate the app **before** creating the window, so becoming key overlaps window setup | up to ~45 ms | low | applied (`a278bd3`+1), not yet measured |
| Set the menu bar **after** the first frame | ~10 ms | low | applied, not yet measured |
| Keyboard layout lookup lazily, or off the main thread (GPUI patch) | ~13 ms | medium (vendor patch) | investigate |
| Power observers after first frame (GPUI patch) | ~8 ms | medium | investigate |
| Instruments App Launch template to confirm AppKit/window costs | — | — | with Xcode now |
| Present-time probe (`addPresentedHandler` on the drawable) to measure to the screen, not the paint | — | dev-only swizzle | later (`research/benchmarking.md` §7.1) |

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
