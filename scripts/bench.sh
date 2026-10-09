#!/usr/bin/env bash
# Runs pile's benchmarks against bench/budgets.json and prints one JSON line per measurement.
#
#   scripts/bench.sh            binary size, edit-log, headless frame benches
#   scripts/bench.sh --launch   also N=5 real launches (opens a window that does not take focus)
#
# Exits non-zero if any measurement is over budget.
set -euo pipefail
cd "$(dirname "$0")/.."

budget() { sed -n "s/.*\"$1\": *\([0-9.]*\).*/\1/p" bench/budgets.json; }
over() { awk -v v="$1" -v b="$2" 'BEGIN { exit !(v > b) }'; }
failed=0
report() { # name value unit budget-key
  local b; b=$(budget "$4")
  local is_over=false
  if [[ -n "$b" ]] && over "$2" "$b"; then is_over=true; failed=1; fi
  printf '{"bench":"%s","value":%s,"unit":"%s","budget":%s,"over":%s}\n' "$1" "$2" "$3" "${b:-null}" "$is_over"
}

cargo build --release -q -p pile
bytes=$(stat -f %z target/release/pile)
report binary_size "$(awk -v b="$bytes" 'BEGIN { printf "%.1f", b / 1048576 }')" MB binary_mb

cargo bench -q -p pile-core --bench log 2>/dev/null || failed=1
cargo bench -q -p pile --bench frame 2>/dev/null || failed=1

if [[ "${1:-}" == "--launch" ]]; then
  runs=5
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  frames=()
  typeable=()
  for _ in $(seq "$runs"); do
    out=$(PILE_BENCH=1 PILE_DIR="$scratch" target/release/pile)
    launch=$(grep '"k":"launch"' <<<"$out")
    frames+=("$(sed -n 's/.*"exec_to_frame_ms":\([0-9.]*\).*/\1/p' <<<"$launch")")
    typeable+=("$(sed -n 's/.*"exec_to_typeable_ms":\([0-9.]*\).*/\1/p' <<<"$launch")")
    idle=$(grep '"k":"sample"' <<<"$out" | tail -1)
  done
  median() { printf '%s\n' "$@" | sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }'; }
  report launch_to_first_frame_p50 "$(median "${frames[@]}")" ms ""
  # The headline: exec until a keystroke goes through the real input path and is painted.
  report launch_to_typing_p50 "$(median "${typeable[@]}")" ms launch_p50_ms
  report idle_cpu "$(sed -n 's/.*"cpu_pct":\([0-9.]*\).*/\1/p' <<<"$idle")" '%' idle_cpu_pct
  report idle_footprint "$(sed -n 's/.*"footprint_mb":\([0-9.]*\).*/\1/p' <<<"$idle")" MB idle_footprint_mb
fi

exit "$failed"
