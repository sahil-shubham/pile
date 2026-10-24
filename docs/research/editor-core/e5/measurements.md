# E5 measurements: pile on `pile_editor::MarkdownEditor`

Measured 2026-10-24 on the uncommitted E5 tree (pile switched to the new editor) against the pre-switch tree, HEAD
`47a4603` (old vendored editor), per `docs/PLAN-editor.md` E5 item 5 and D23 layer 4. Same Mac, same day for
"HEAD" and "now"; "baseline" is `docs/SPIKES.md` (2026-10-13) / `parity.md` §6. Budgets are the tripwires in
`bench/budgets.json`.

## Results

| Measure | Baseline (SPIKES) | HEAD 47a4603 | Now (E5) | Delta vs HEAD | Budget | Verdict |
|---|---|---|---|---|---|---|
| Keystroke → frame p50, headless 25 KB | 0.7 ms | 0.76 ms¹ | **0.33 ms** | −57 % | — | better |
| Keystroke → frame p99, headless 25 KB | 1.1 ms | 1.18 ms¹ | **0.57 ms** | −52 % | 16 ms | pass, better |
| Keystroke → frame worst, headless 25 KB | — | 3.04 ms¹ | 2.04 ms | −33 % | — | better |
| First render, headless 25 KB | 42 ms | 42.4 ms¹ | **26.0 ms** | −39 % | 100 ms | pass, better |
| Paste 1 MB, frame | — | — | 14.6 ms | — | 28 ms | pass |
| Scroll frame p50 / p99 | — | — | 0.17 / 0.26 ms | — | p99 0.5 ms | pass |
| Mac binary, release (`panic = "unwind"`, the tree as is) | 11.8 MB | 12,490,320 B (abort) | **15,681,488 B** (14.96 MiB) | +3,191,168 B (+25.5 %) | 20 MB | pass (the bench's 11.8 MB is no longer the size) |
| Mac binary, same tree with `panic = "abort"` | — | 12,490,320 B (11.91 MiB) | 13,167,712 B (12.56 MiB) | **+677,392 B (+5.4 %)**: the new editor itself | 20 MB | pass |
| Cost of unwinding (now unwind − now abort) | — | — | **+2,513,776 B (+19.1 %)** | — | — | D23 layer 4's price |
| Mac binary, `--features profiler` (what `bench.sh` reports) | 11.8 MB | 12,573,328 B (11.99 MiB) | 15,764,512 B unwind / 13,234,208 B abort | +3,191,184 B / +660,880 B | 20 MB | pass |
| Launch → typing p50 (p90), journal | 262 (278) ms | 189.3 (205.4) ms | **182.9 (195.9) ms** | −6.4 ms (−3 %) | 300 ms | pass, same within noise |
| Launch → typing p50 (p90), 2.4 KB note | 311 (337) ms | 266.3 (326.8) ms | **274.6 (297.3) ms** | +8.3 ms (+3 %) | 300 ms | pass, same within noise² |
| Launch → typing p50 (p90), 104 KB note | 492 (561) ms | 369.7 (377.1) ms | **205.4 (217.1) ms** | **−164 ms (−44 %)** | 300 ms | pass (HEAD was over) |
| Keystroke → painted p99, journal / 2.4 KB / 104 KB | 16.3 / 17.3 / 17.5 ms | 19.0 / 17.7 / 18.2 ms | 18.5 / 17.4 / 16.9 ms | −0.5 / −0.3 / −1.3 ms | 16 ms | over, as before (60 Hz tick floor, SPIKES) |
| Idle footprint, journal / 2.4 KB / 104 KB | 39.5 / 46.8 / 51.9 MB | 39.8 / 47.0 / 53.9 MB | 39.7 / 40.1 / 41.6 MB | −0.1 / −6.9 / −12.3 MB | 150 MB | pass |
| Idle CPU p50 | 0.5–0.6 % | 0.5–0.7 % | 0.5–0.7 % | none | 0.5 % | over on some rounds, unchanged |
| iOS app size | 16.8 MB | not measured³ | not measured³ | | — | |

¹ Measured by the agent that did the switch, on HEAD 47a4603 before switching (its binary figure, 12,506,832 B, is
within 0.2 % of the 12,490,320 B rebuilt here).

² Launch → typing: SPIKES's method, 3 rounds per case, each 2 warm-ups + 12 launches of HEAD and of now,
alternated launch by launch (journal round 1 kept 11 of HEAD's/now's 12 after one record went missing). The cell is
the median of the three rounds' p50 (p90 likewise). Per-round p50, HEAD / now: journal 186.1/182.1, 189.3/182.9,
209.2/219.3; 2.4 KB 266.3/244.7, 294.2/283.2, 265.6/274.6; 104 KB 485.6/243.7, 364.3/201.0, 369.7/205.4. Rounds
swing by ±20–30 ms with system load (other agents were building; see Load), which is the 2.4 KB case's +8 ms: its
pile phases (editor → page → first draw) are 9 + 8 ms now, and the extra time sits in exec → window (AppKit, GPUI).
The 104 KB win is the page → first draw phase: 155.6 ms on HEAD (the vendored editor taking in the text) → 4.4 ms.
The SPIKES column is 11 days older and a different build; compare HEAD with now.

³ `scripts/ios.sh device|bench` build the release app only for a paired iPhone (they look up its UDID first);
the iPhone was "unavailable" to `devicectl`, so no release iOS app could be built. `ios.sh sim --release` builds a
simulator app, which is not the same binary as the 16.8 MB device app, so it was not used.

Size in MiB = bytes / 1,048,576, as `bench.sh` reports. Every binary is stripped, fat LTO, one codegen unit.

## Reading

- The new editor is faster on every frame measure: keystroke → frame about half, the 25 KB page's first render
  ~39 % less.
- Launch → typing is unchanged for the journal and a small note, and 44 % faster for the 104 KB note (now under the
  300 ms tripwire it used to break); the large note's idle footprint drops 12 MB.
- The editor itself costs ~0.65 MiB of binary (abort vs abort). The rise to 14.96 MiB is almost all unwinding
  (`panic = "unwind"` for the `catch_unwind` around a parse, D23 layer 4): +2.4 MiB, 19 % of the binary. Under the
  20 MB tripwire, but the SPIKES 11.8 MB line needs replacing.

## Load

`uptime` 1-min load before each timed step: frame bench 2.51. Builds were not timed. Each launch round started only
with load < 4 and the screen unlocked; loads at round start: journal 3.96, 3.14, 3.79; 2.4 KB 3.75, 3.87, 3.67;
104 KB 3.55, 3.42, 2.73. Other agents' builds raised it during rounds (8.96 seen at 19:05, in the 2.4 KB case's
second round); alternating HEAD and now launch by launch puts both under the same load. A first attempt at the
journal's rounds 2–3 and the 2.4 KB case ran while the screen was locked (every launch timed out) and was discarded.

## Commands

```sh
# 1. Headless frame bench, 3 runs, medians taken per field
uptime; for i in 1 2 3; do cargo bench -q -p pile --bench frame 2>/dev/null; done

# 3. Binary sizes (own target dirs; the shared target/ was being cleaned by another job)
for f in "" "--features profiler"; do
  CARGO_TARGET_DIR=/tmp/e5m-cur cargo build --release -q -p pile $f; stat -f %z /tmp/e5m-cur/release/pile
  CARGO_TARGET_DIR=/tmp/e5m-abort CARGO_PROFILE_RELEASE_PANIC=abort cargo build --release -q -p pile $f
  stat -f %z /tmp/e5m-abort/release/pile
done
git worktree add --detach /tmp/pile-head 47a4603   # removed afterwards: git worktree remove /tmp/pile-head
(cd /tmp/pile-head && for f in "" "--features profiler"; do
  CARGO_TARGET_DIR=/tmp/e5m-head cargo build --release -q -p pile $f; stat -f %z /tmp/e5m-head/release/pile; done)

# 2. Launch → typing: SPIKES's method (scripts/bench.sh --launch: bench_launch.py on a profiler bundle, a copy of
#    ~/Pile with Vim off, 2 warm-ups + 12, bench_summary.py), HEAD and now alternated launch by launch,
#    3 rounds per case; cases: today's page, --open days/2024-08-12.md (2.4 KB), --open days/2025-10-23.md (104 KB)
(cd /tmp/pile-head && PILE_FEATURES=profiler CARGO_TARGET_DIR=/tmp/e5m-head scripts/bundle.sh)
PILE_FEATURES=profiler CARGO_TARGET_DIR=/tmp/e5m-cur scripts/bundle.sh
caffeinate -dimsu /tmp/e5m-launch.sh
python3 scripts/bench_summary.py 2 < /tmp/e5m-launch/<case>-<head|cur>-<round>.jsonl
```
