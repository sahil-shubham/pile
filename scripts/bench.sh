#!/usr/bin/env bash
# Runs pile's benchmarks against bench/budgets.json (tripwires; the baseline lives in docs/SPIKES.md).
#
#   scripts/bench.sh                    binary size, edit-log bench, headless frame bench (its stock
#                                       section, then one draw per key with the sidebar closed and
#                                       open: time and instructions per key), merge bench
#   scripts/bench.sh --launch [N]       also N real launches of pile.app (default 20, +2 warm-ups discarded),
#                                       opened through Launch Services like a click: each opens a focused
#                                       window, types into it, idles, and quits. Takes the foreground.
#     --pile DIR                        launch on a copy of the pile at DIR instead of an empty one (the
#                                       copy is what gets typed into; DIR is never written)
#     --open FILE                       open FILE (relative to the pile) instead of today's page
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
cargo bench -q -p pile-merge --bench merge 2>/dev/null || failed=1
# The merge engine as a web page would load it (crates/pile-merge/wasm).
(cd crates/pile-merge/wasm && cargo build -q --release --target wasm32-unknown-unknown)
wasm_kb=$(( $(stat -f %z target/wasm32-unknown-unknown/release/pile_merge_wasm.wasm) / 1024 ))
over=$( (( wasm_kb > $(budget merge_wasm_kb) )) && echo true || echo false)
[[ $over == true ]] && failed=1
printf '{"bench":"merge_wasm","value":%s,"unit":"KB","budget":%s,"over":%s}\n' "$wasm_kb" "$(budget merge_wasm_kb)" "$over"

launch=false runs=20 pile_src="" open_rel=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --launch) launch=true; if [[ ${2:-} =~ ^[0-9]+$ ]]; then runs=$2; shift; fi ;;
    --pile) pile_src=$2; shift ;;
    --open) open_rel=$2; shift ;;
    *) echo "bench: unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done

if $launch; then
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
  pile_dir=$scratch
  if [[ -n $pile_src ]]; then
    pile_dir=$scratch/pile
    # Not sockets or devices (a stale `.pile/ui.sock` would stop ditto and cp).
    rsync -a --no-specials --no-devices "$pile_src/" "$pile_dir/"
    # The probe types a character; in Vim's Normal mode that would be a command, not typing.
    settings=$pile_dir/.pile/settings.json
    [[ -f $settings ]] && python3 -c 'import json,sys; p=sys.argv[1]; s=json.load(open(p)); s.setdefault("editor", {})["vim"]=False; json.dump(s, open(p, "w"))' "$settings"
  fi
  open_path=()
  if [[ -n $open_rel ]]; then
    [[ -f $pile_dir/$open_rel ]] || { echo "bench: no $open_rel in the pile" >&2; exit 2; }
    open_path=("$pile_dir/$open_rel")
  fi
  # The bundle as installed, but with GPUI's histograms compiled in.
  PILE_FEATURES=profiler scripts/bundle.sh >/dev/null
  python3 scripts/bench_launch.py target/release/bundle/pile.app $((runs + warmups)) "$pile_dir" \
    ${open_path[@]+"${open_path[@]}"} | python3 scripts/bench_summary.py "$warmups" || failed=1
fi

exit "$failed"
