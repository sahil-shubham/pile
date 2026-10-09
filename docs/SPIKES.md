# Spikes and measurements

Answers to the M0 spikes (`PLAN-v0-core-flows.md` §10) and the perf baseline, with how each was measured.
Re-measure with `scripts/bench.sh [--launch]`; budgets live in `bench/budgets.json`.

## Perf baseline (2026-10-09, M-series Mac, macOS 27.0, release build)

| Measurement | Value | Budget | How |
|---|---|---|---|
| Binary size (stripped, LTO) | 6.6 MB | 20 MB | `target/release/pile` |
| **Launch to typing**, p50 of 5 | **197 ms** | 300 ms | kernel exec → a synthetic `x` goes through the window's real input path into the page and the frame showing it is painted |
| Launch to first frame, p50 of 5 | 147 ms | — | kernel exec → first frame with the page |
| Idle CPU, window open | 0.5 % | 0.5 % | average over 5 s, measured 2 s after launch settles |
| Idle memory (physical footprint) | 88 MB | 150 MB | Activity Monitor's "Memory" for the process |
| Keystroke → frame, 25 KB page, styled | p50 0.75 ms, p99 1.5 ms, worst 2.1 ms | p99 16 ms | headless, real text system, layout + paint (no GPU present). A ~250-keystroke session replayed through the real bindings: typing at the end, typo fixes with backspace and ⌥⌫, Enter, ⌘V, arrows, ⌘Z/⌘⇧Z, and typing at the top of the page. The bench checks the saved page ends up as a person would expect, or the timings don't count. The markdown styling (a full pulldown-cmark reparse per change) added ~0.1 ms at p99 |
| First render of a 25 KB page | 39 ms | 100 ms | headless, window open + page open + first layout/paint |
| Edit-log record (one 100 ms batch) | p99 61 µs | 1 ms | 5,000 batches typed into a 25 KB page |
| Save (atomic write + `F_FULLFSYNC`) | p50 12 ms | 15 ms | 25 KB page; runs off the typing path |
| Reopen a page with 5,000 logged edits | 4 ms | 100 ms | replay with hash checks at run boundaries (was 94 ms checking every edit) |

Notes:
- The launch bench opens a real window **without taking focus**; it measures pile's side of "you can type". Window
  activation by macOS (the window becoming key when you click the Dock icon) isn't included.
- In normal use, each launch is recorded in `.pile/perf.jsonl` with "typeable" defined as the first frame where the
  window is active and the caret is in the page. Footprint and CPU are sampled every minute. `pile perf` summarises.
- Acceptance 1 in the core-flows plan asks for ≤ 150 ms warm launch to caret. We're at 197 ms to typing and 147 ms to
  first frame; the gap is open work.
- Idle CPU sits right at its budget. The likely cause is the caret blink repainting twice a second; look into it
  before raising the budget.

## S1: the editor for prose (partly answered)

- **Soft wrap with a proportional font**: works. gpui-base `Editor` wraps at the 680 px column with the system font
  at 17 px and line height 1.65 (headless snapshots, light and dark).
- **Typing speed on a 25 KB page**: p99 1.4 ms per keystroke frame, far inside the 16 ms budget.
- **Undo**: base undo works and is logged with `src: undo` (window test).
- **Still open**:
  - IME and emoji through a real input method;
  - ~~the markdown styling layer's cost per keystroke~~: answered, ~0.1 ms at p99 on a 25 KB page (full reparse per
    change; incremental parsing isn't needed at this size);
  - programmatic fold of frontmatter (the editor currently only ever sees the body, so this may not be needed);
  - `fade_out` for focus mode.

## Findings along the way

- `gpui-component 0.7.1` isn't in a stale local crates.io index cache; enabling `gpui-kit/test-support` needed an
  index refresh (`cargo info gpui-component@0.7.1`) before it resolved.
- The headless renderer (`HeadlessAppContext` + `current_headless_renderer`) gives real Metal screenshots without
  Screen Recording permission: `cargo run -p pile --example snapshot -- out.png "text"` (`PILE_APPEARANCE=dark`
  for dark). Its executor runs on a simulated clock: run tasks until parked, then advance the clock.
- The window reports the system appearance when it opens, so a style override must be applied after the window opens.
