#!/usr/bin/env python3
"""Summarises PILE_BENCH launch records (JSON lines on stdin) against bench/budgets.json, or the
file after `--budgets` (the iPhone's: bench/budgets-ios.json).

Per launch phase: p50/p90/min/max. Keystrokes: p50/p95/p99/max over all samples. Idle: CPU and
footprint. GPUI's own histograms if the binary was built with `--features profiler`.
Prints JSON lines `{"bench", "value", "unit", "budget", "over"}` for gated measures, then a table.
Exits 1 if a gated measure is over its budget.
"""
import json, statistics, sys
from pathlib import Path

args = sys.argv[1:]
budgets_path = Path(__file__).parent.parent / "bench/budgets.json"
if "--budgets" in args:
    at = args.index("--budgets")
    budgets_path = Path(args[at + 1])
    del args[at:at + 2]
warmups = int(args[0]) if args else 0
budgets = json.loads(budgets_path.read_text())
records = [json.loads(line) for line in sys.stdin if line.startswith("{")]

def runs(kind):
    return [r for r in records if r.get("k") == kind]

launches = runs("launch")[warmups:]
keystrokes = sorted(ms for r in runs("keystrokes")[warmups:] for ms in r["ms"])
idle = runs("sample")[warmups:]
gpui = runs("gpui")[warmups:]

def q(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, round(p * (len(values) - 1)))]

failed = False
def gate(name, value, unit, key):
    global failed
    budget = budgets.get(key)
    over = budget is not None and value > budget
    failed |= over
    print(json.dumps({"bench": name, "value": round(value, 2), "unit": unit, "budget": budget, "over": over}))

typing = [r["exec_to_typeable_ms"] for r in launches if r.get("exec_to_typeable_ms")]
opened = [r["open_to_exec_ms"] + r["exec_to_typeable_ms"] for r in launches
          if r.get("open_to_exec_ms") is not None and r.get("exec_to_typeable_ms")]
if opened:
    gate("open_to_typing_p50", statistics.median(opened), "ms", "launch_p50_ms")
elif typing:
    gate("launch_to_typing_p50", statistics.median(typing), "ms", "launch_p50_ms")
if keystrokes:
    gate("keystroke_to_painted_p99", q(keystrokes, 0.99), "ms", "keystroke_frame_p99_ms")
if idle:
    gate("idle_cpu_p50", statistics.median(r["cpu_pct"] for r in idle), "%", "idle_cpu_pct")
    gate("idle_footprint_p50", statistics.median(r["footprint_mb"] for r in idle), "MB", "idle_footprint_mb")

print(f"\n{len(launches)} launches (after discarding {warmups} warm-ups)", file=sys.stderr)
phases = {}
for r in launches:
    if r.get("open_to_exec_ms") is not None:
        phases.setdefault("open → exec (Launch Services)", []).append(r["open_to_exec_ms"])
    seq = [("exec", 0.0)] + r["marks"]
    for (a, ta), (b, tb) in zip(seq, seq[1:]):
        phases.setdefault(f"{a} → {b}", []).append(tb - ta)
phases["TOTAL exec → typing"] = typing
phases["TOTAL open → typing"] = opened
for name, v in phases.items():
    if v:
        print(f"  {name:38} p50 {q(v, .5):6.1f}  p90 {q(v, .9):6.1f}  min {min(v):6.1f}  max {max(v):6.1f}", file=sys.stderr)
if keystrokes:
    print(f"keystroke → painted, {len(keystrokes)} samples: p50 {q(keystrokes, .5):.1f}  p95 {q(keystrokes, .95):.1f}"
          f"  p99 {q(keystrokes, .99):.1f}  max {keystrokes[-1]:.1f} ms", file=sys.stderr)
for g in gpui[-1:]:
    i = g["input_to_present_ms"]
    if not i["n"]:
        print("GPUI input → present: empty (it counts system key events; the bench's keys are synthetic)", file=sys.stderr)
        continue
    print(f"GPUI input → present (last run, CPU side), n={i['n']}: p50 {i['p50']}  p95 {i['p95']}  p99 {i['p99']}  max {i['max']} ms",
          file=sys.stderr)
if idle:
    print(f"idle: CPU p50 {statistics.median(r['cpu_pct'] for r in idle):.2f}%  "
          f"footprint p50 {statistics.median(r['footprint_mb'] for r in idle):.1f} MB", file=sys.stderr)
sys.exit(1 if failed else 0)
