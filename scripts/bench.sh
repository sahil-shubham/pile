#!/usr/bin/env bash
# Runs pile's benchmarks against bench/budgets.json (tripwires; the baseline lives in docs/SPIKES.md).
#
#   scripts/bench.sh               binary size, edit-log bench, headless frame bench
#   scripts/bench.sh --launch [N]  also N real launches of pile.app (default 20, +2 warm-ups discarded),
#                                  opened through Launch Services like a click: each opens a focused
#                                  window, types into it, idles, and quits. Takes the foreground.
#
# Don't run it alongside a build or another bench: everything here is timing.
set -euo pipefail
cd "$(dirname "$0")/.."

failed=0
budget() { sed -n "s/.*\"$1\": *\([0-9.]*\).*/\1/p" bench/budgets.json; }

cargo build --release -q -p pile --features profiler
bytes=$(stat -f %z target/release/pile)
size=$(awk -v b="$bytes" 'BEGIN { printf "%.1f", b / 1048576 }')
over=$(awk -v v="$size" -v b="$(budget binary_mb)" 'BEGIN { print (v > b) ? "true" : "false" }')
[[ $over == true ]] && failed=1
printf '{"bench":"binary_size","value":%s,"unit":"MB","budget":%s,"over":%s}\n' "$size" "$(budget binary_mb)" "$over"

cargo bench -q -p pile-core --bench log 2>/dev/null || failed=1
cargo bench -q -p pile --bench frame 2>/dev/null || failed=1

if [[ "${1:-}" == "--launch" ]]; then
  runs=${2:-20}
  # Fail closed: a locked screen or sleeping display stops windows from becoming key, and a
  # throttled or blocked window would record a number that isn't pile's.
  state=$(swift -e 'import CoreGraphics; let d = CGSessionCopyCurrentDictionary() as? [String: Any]; print((d?["CGSSessionScreenIsLocked"] as? Int ?? 0) == 1 ? "locked" : (CGDisplayIsAsleep(CGMainDisplayID()) != 0 ? "asleep" : "ok"))' 2>/dev/null || echo unknown)
  if [[ $state != ok ]]; then
    echo "bench: screen is $state; launch benchmarks need an unlocked, awake display" >&2
    exit 2
  fi
  warmups=2
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  # The bundle as installed, but with GPUI's histograms compiled in.
  PILE_FEATURES=profiler scripts/bundle.sh >/dev/null
  python3 scripts/bench_launch.py target/release/bundle/pile.app $((runs + warmups)) "$scratch" |
    python3 scripts/bench_summary.py "$warmups" || failed=1
fi

exit "$failed"
