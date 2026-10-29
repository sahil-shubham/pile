import Pilot

/-! `lake exe check`: runs the explicit-state checker over every model and design. -/

def report {σ α : Type} [Repr α] (label : String) (r : Check.Result σ α)
    (explain : σ → String := fun _ => "") : IO Unit := do
  IO.println s!"{label}: {r.states} states"
  match r.found with
  | none => IO.println "  no violation"
  | some (trace, s) =>
    IO.println s!"  violation after {trace.length} steps:"
    for a in trace do
      IO.println s!"    {reprStr a}"
    let e := explain s
    if e != "" then IO.println s!"  {e}"

def timed {β : Type} (f : Unit → β) : IO (β × Nat) := do
  let t0 ← IO.monoMsNow
  let r := f ()
  let t1 ← IO.monoMsNow
  return (r, t1 - t0)

def main : IO Unit := do
  IO.println "== Benchmark 1, registry safety (two devices) =="
  for d in [Registry.Design.old, .fixed] do
    let (r, ms) ← timed fun _ => Check.search (Registry.sys d) (·.letIn)
    report s!"{reprStr d} ({ms} ms)" r

  IO.println "\n== Benchmark 1, manifest liveness: a device stuck on 304 (two devices) =="
  for d in [Manifests.Design.old, .built, .builtQuiet] do
    let (r, ms) ← timed fun _ => Check.search (Manifests.sys d) Manifests.stuck2
    report s!"{reprStr d} ({ms} ms)" r

  IO.println "\n== Benchmark 2, saving under power loss (three saves) =="
  let progs := [("correct", Save.correct), ("pileToday", Save.pileToday),
    ("ackEarly", Save.ackEarly), ("ackBeforeDirFlush", Save.ackBeforeDirFlush),
    ("recordBeforeDirFlush", Save.recordBeforeDirFlush), ("noTmpFlush", Save.noTmpFlush)]
  for (name, prog) in progs do
    let (r, ms) ← timed fun _ => Check.search (Save.sys prog 3) Save.bad
    let explain (s : Save.S) : String :=
      match (Save.crashes s).find? (fun (k, pg) => !decide (Save.Ok s k pg)) with
      | some (k, pg) =>
        s!"power lost here, {k} log records left, page {reprStr pg}: " ++
          String.intercalate "; " (Save.broken s k pg)
      | none => ""
    report s!"{name} ({ms} ms)" r explain
