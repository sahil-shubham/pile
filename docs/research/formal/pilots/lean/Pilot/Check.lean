import Std.Data.HashMap

/-!
# A breadth-first model checker, written for the pilot

Lean has no model checker of its own: this is ~50 lines over `Std.HashMap`. It explores every
state reachable from `init` through `next` (states deduplicated by `key`) and returns the number
of distinct states and, if one is `bad`, the shortest list of actions that reaches it.

Its answer is not a proof (it runs as compiled code, outside the kernel); the theorems in the
other files are. It is what finds counterexamples quickly and shows them readably.
-/

namespace Check

open Std

structure Sys (σ α κ : Type) where
  init : List σ
  next : σ → List (α × σ)
  key : σ → κ

structure Result (σ α : Type) where
  states : Nat
  /-- The shortest trace to a bad state, and that state. -/
  found : Option (List α × σ)

def search {σ α κ : Type} [BEq κ] [Hashable κ] (sys : Sys σ α κ) (bad : σ → Bool) :
    Result σ α := Id.run do
  let mut parent : HashMap κ (Option (κ × α)) := {}
  let mut queue : Array σ := #[]
  for s in sys.init do
    if !parent.contains (sys.key s) then
      parent := parent.insert (sys.key s) none
      queue := queue.push s
  let mut i := 0
  let mut found : Option σ := none
  while h : i < queue.size do
    let s := queue[i]
    i := i + 1
    if bad s then
      found := some s
      break
    for (a, t) in sys.next s do
      let k := sys.key t
      if !parent.contains k then
        parent := parent.insert k (some (sys.key s, a))
        queue := queue.push t
  match found with
  | none => return { states := queue.size, found := none }
  | some s =>
    let mut acts : List α := []
    let mut cur := sys.key s
    for _ in [0:queue.size] do
      match parent.get? cur with
      | some (some (p, a)) =>
        acts := a :: acts
        cur := p
      | _ => break
    return { states := queue.size, found := some (acts, s) }

end Check
