import Pilot.Check

/-!
# Benchmark 1, part 1: the device registry kept in two stores

The registry lives as write-once notes in R2 (`s/`) and as a copy in the Durable Object's
storage (`crates/pile-server-worker/src/doorbell.rs`). A removal writes its note to R2 first,
then to the copy.

* **old**: a failed copy was only logged (the removal still answered 200), and a fresh DO
  instance loaded its own copy (always non-empty once a device has joined), never R2.
* **fixed** (as built): a fresh instance rebuilds from R2 (`LocalControl::load_reconciled`,
  `crates/pile-server/src/control.rs:106`); a request whose copy can't be stored fails with 503
  (`doorbell.rs:240-241`).

Safety: once a removal has been acknowledged, that device is never let through again.
`letIn` is a ghost flag set when a request from such a device is let through.
-/

namespace Registry

inductive Design
  | old
  | fixed
  deriving DecidableEq, Repr

/-- `f` with `d` in. -/
def add {D : Type} [DecidableEq D] (f : D → Bool) (d : D) : D → Bool :=
  fun x => if x = d then true else f x

/-- `f` with `d` out. -/
def del {D : Type} [DecidableEq D] (f : D → Bool) (d : D) : D → Bool :=
  fun x => if x = d then false else f x

/-- Sets of devices are `D → Bool`; `D` is any type of device ids (unbounded in the proof). -/
structure S (D : Type) where
  /-- Removal notes in R2. -/
  r2 : D → Bool
  /-- Removal notes in the DO's stored copy. -/
  copy : D → Bool
  /-- The live DO instance's in-memory registry (its removed devices); `none`: no instance. -/
  mem : Option (D → Bool)
  /-- Removals written to R2 whose request hasn't answered yet. -/
  inflight : D → Bool
  /-- Removals answered 200 to the device that asked. -/
  acked : D → Bool
  /-- Ghost: a request from a device whose removal was acknowledged was let through. -/
  letIn : Bool

def init {D : Type} : S D :=
  { r2 := fun _ => false, copy := fun _ => false, mem := none,
    inflight := fun _ => false, acked := fun _ => false, letIn := false }

inductive Act (D : Type)
  /-- A fresh DO instance builds its registry. -/
  | load
  /-- `POST /v1/devices/d/remove`: the note goes to R2, then into memory. -/
  | remove (d : D)
  /-- The copy of the note is stored; the removal is answered 200. -/
  | copyOk (d : D)
  /-- Storing the copy fails. -/
  | copyFail (d : D)
  /-- The DO instance is reset (evicted, redeployed, crashed); in-flight requests die. -/
  | reset
  /-- A signed request from `d` reaches the registry's check. -/
  | request (d : D)
  deriving Repr

variable {D : Type} [DecidableEq D]

/-- One step; `none` when the action isn't enabled. -/
def step (design : Design) : Act D → S D → Option (S D)
  | .load, s =>
    if s.mem.isNone then
      some { s with mem := some (match design with | .old => s.copy | .fixed => s.r2) }
    else none
  | .remove d, s =>
    match s.mem with
    | some m =>
      if m d = false ∧ s.inflight d = false then
        some { s with r2 := add s.r2 d, mem := some (add m d), inflight := add s.inflight d }
      else none
    | none => none
  | .copyOk d, s =>
    if s.inflight d = true ∧ s.mem.isSome then
      some { s with copy := add s.copy d, inflight := del s.inflight d, acked := add s.acked d }
    else none
  | .copyFail d, s =>
    if s.inflight d = true ∧ s.mem.isSome then
      some { s with
        inflight := del s.inflight d
        acked := match design with | .old => add s.acked d | .fixed => s.acked }
    else none
  | .reset, s => some { s with mem := none, inflight := fun _ => false }
  | .request d, s =>
    match s.mem with
    | some m => if m d = false then some { s with letIn := s.letIn || s.acked d } else none
    | none => none

inductive Reach (design : Design) : S D → Prop
  | init : Reach design init
  | next {s t : S D} (a : Act D) : Reach design s → step design a s = some t → Reach design t

/-! ## The fixed design: proved for any number of devices and any history -/

/-- The inductive invariant. -/
def Inv (s : S D) : Prop :=
  (∀ d, s.acked d = true → s.r2 d = true) ∧
  (∀ d, s.inflight d = true → s.r2 d = true) ∧
  (∀ m, s.mem = some m → ∀ d, s.r2 d = true → m d = true) ∧
  s.letIn = false

omit [DecidableEq D] in
theorem inv_init : Inv (init : S D) := by
  simp [Inv, init]

theorem inv_step {a : Act D} {s t : S D} (h : Inv s) (hs : step .fixed a s = some t) :
    Inv t := by
  obtain ⟨hA, hI, hM, hL⟩ := h
  cases a with
  | load =>
    simp only [step] at hs
    split at hs <;> simp at hs
    subst hs
    refine ⟨hA, hI, ?_, hL⟩
    intro m hm d hd
    simp at hm; subst hm; exact hd
  | remove d =>
    simp only [step] at hs
    split at hs
    · rename_i m hmem
      split at hs <;> simp at hs
      subst hs
      refine ⟨?_, ?_, ?_, hL⟩
      · intro x hx; simp [add]; exact Or.inr (hA x hx)
      · intro x hx; simp [add] at hx ⊢
        rcases hx with hx | hx
        · exact Or.inl hx
        · exact Or.inr (hI x hx)
      · intro m' hm' x hx
        simp at hm'; subst hm'
        simp [add] at hx ⊢
        rcases hx with hx | hx
        · exact Or.inl hx
        · exact Or.inr (hM m hmem x hx)
    · simp at hs
  | copyOk d =>
    simp only [step] at hs
    split at hs <;> simp at hs
    rename_i hc
    subst hs
    refine ⟨?_, ?_, hM, hL⟩
    · intro x hx; simp [add] at hx
      rcases hx with hx | hx
      · subst hx; exact hI _ hc.1
      · exact hA x hx
    · intro x hx; simp [del] at hx; exact hI x hx.2
  | copyFail d =>
    simp only [step] at hs
    split at hs <;> simp at hs
    subst hs
    refine ⟨hA, ?_, hM, hL⟩
    intro x hx; simp [del] at hx; exact hI x hx.2
  | reset =>
    simp only [step] at hs
    simp at hs; subst hs
    exact ⟨hA, by simp, by simp, hL⟩
  | request d =>
    simp only [step] at hs
    split at hs
    · rename_i m hmem
      split at hs <;> simp at hs
      rename_i hfree
      subst hs
      refine ⟨hA, hI, hM, ?_⟩
      simp [hL]
      -- an acknowledged removal is in R2, so in memory: the request was refused.
      cases hacked : s.acked d
      · rfl
      · have := hM m hmem d (hA d hacked); simp [hfree] at this
    · simp at hs

theorem inv_reach {s : S D} (h : Reach .fixed s) : Inv s := by
  induction h with
  | init => exact inv_init
  | next _ _ hs ih => exact inv_step ih hs

/-- **Safety of the fixed design**: no device whose removal was acknowledged is ever let in. -/
theorem fixed_safe {s : S D} (h : Reach .fixed s) : s.letIn = false :=
  (inv_reach h).2.2.2

/-! ## The old design: a counterexample, checked by the kernel -/

def run (design : Design) : List (Act D) → S D → Option (S D)
  | [], s => some s
  | a :: as, s => (step design a s).bind (run design as)

theorem run_reach {design : Design} {as : List (Act D)} {s t : S D} (hs : Reach design s)
    (h : run design as s = some t) : Reach design t := by
  induction as generalizing s with
  | nil => simp [run] at h; exact h ▸ hs
  | cons a as ih =>
    simp only [run] at h
    cases hstep : step design a s with
    | none => simp [hstep] at h
    | some u => rw [hstep] at h; exact ih (Reach.next a hs hstep) h

/-- One device (`Unit`) removed by another: its copy fails, the DO resets, the new instance
loads its copy, and the removed device gets in. -/
def oldBug : List (Act Unit) := [.load, .remove (), .copyFail (), .reset, .load, .request ()]

theorem oldBug_runs : ((run .old oldBug init).map (·.letIn)) = some true := by decide

theorem old_unsafe : ∃ s : S Unit, Reach .old s ∧ s.letIn = true := by
  have h := oldBug_runs
  cases hr : run .old oldBug init with
  | none => rw [hr] at h; simp at h
  | some t => rw [hr] at h; simp at h; exact ⟨t, run_reach .init hr, h⟩

/-! ## The same model, explored by the checker (two devices) -/

def acts : List (Act Bool) :=
  [.load, .reset] ++ [false, true].flatMap fun d => [.remove d, .copyOk d, .copyFail d, .request d]

def key (s : S Bool) : List Bool :=
  let fs := [s.r2, s.copy, s.inflight, s.acked, s.mem.getD (fun _ => false)]
  fs.flatMap (fun f => [f false, f true]) ++ [s.mem.isSome, s.letIn]

def sys (design : Design) : Check.Sys (S Bool) (Act Bool) (List Bool) :=
  { init := [init], next := fun s => acts.filterMap fun a => (step design a s).map (a, ·), key }

end Registry
