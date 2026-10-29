import Pilot.Check

/-!
# Benchmark 1, part 2: every manifest written is eventually seen (liveness)

A device lists `m/` with `If-None-Match: <generation>`; the server answers 304 when the
generation hasn't moved and no change is pending (`crates/pile-server/src/gateway.rs:258-269`).
A manifest write is `manifest_begin` → R2 put → `manifests_changed` (`gateway.rs:204-211`).

* **old**: no pending record; the end (`manifests_changed`) lost means the generation never
  moves for that write.
* **built** (as built): the begin is stored before the put (`control.rs:203`); while pending,
  no 304; a change pending past `PENDING_GRACE` is finished by the next request
  (`control.rs:175-192`); a fresh DO instance finishes stored pending changes at once
  (`control.rs:158-163`, `doorbell.rs:104`) and starts a new epoch (`doorbell.rs:92-94`).
* **builtQuiet**: as built, assuming neither a DO restart nor the grace expiry falls between a
  change's begin and its put landing.

Generations are abstracted: `cur d` says the device's last listing carries the current
generation, so its next conditional listing may answer 304. `behind d` says R2 holds a manifest
the device hasn't listed. One writer (another device) writes one manifest at a time.
-/

namespace Manifests

inductive Design
  | old
  | built
  | builtQuiet
  deriving DecidableEq, Repr

inductive Phase
  | idle
  | begun
  | landed
  deriving DecidableEq, Repr, Hashable

structure S (D : Type) where
  phase : Phase
  pending : Bool
  behind : D → Bool
  cur : D → Bool

def init {D : Type} : S D :=
  { phase := .idle, pending := false, behind := fun _ => false, cur := fun _ => false }

inductive Act (D : Type)
  | begin
  | write
  /-- `manifests_changed` arrives: the generation moves on, the others are rung. -/
  | finish
  /-- It doesn't (Worker out of time, the DO not answering, the client hung up). -/
  | lose
  /-- A pending change older than `PENDING_GRACE` is finished by the next request. -/
  | grace
  /-- The DO restarts: a new epoch; stored pending changes are finished at once. -/
  | reset
  /-- Device `d` lists `m/` with its last generation. -/
  | poll (d : D)
  deriving Repr

variable {D : Type} [DecidableEq D]

def set (f : D → Bool) (d : D) (b : Bool) : D → Bool := fun x => if x = d then b else f x

/-- Restarts and grace expiries are allowed in this phase. -/
def quietOk (design : Design) (p : Phase) : Bool := design != .builtQuiet || p != .begun

def step (design : Design) : Act D → S D → Option (S D)
  | .begin, s =>
    if s.phase = .idle then some { s with phase := .begun, pending := design != .old } else none
  | .write, s =>
    if s.phase = .begun then some { s with phase := .landed, behind := fun _ => true } else none
  | .finish, s =>
    if s.phase = .landed then
      some { s with phase := .idle, pending := false, cur := fun _ => false }
    else none
  | .lose, s => if s.phase = .landed then some { s with phase := .idle } else none
  | .grace, s =>
    if s.pending ∧ quietOk design s.phase then
      some { s with pending := false, cur := fun _ => false }
    else none
  | .reset, s =>
    if quietOk design s.phase then some { s with pending := false, cur := fun _ => false }
    else none
  | .poll d, s =>
    if s.cur d ∧ !s.pending then some s -- 304: nothing new
    else some { s with cur := set s.cur d true, behind := set s.behind d false }

inductive Reach (design : Design) : S D → Prop
  | init : Reach design init
  | next {s t : S D} (a : Act D) : Reach design s → step design a s = some t → Reach design t

/-- An infinite run from a reachable state. -/
structure Run (design : Design) (D : Type) [DecidableEq D] where
  σ : Nat → S D
  act : Nat → Act D
  start : Reach design (σ 0)
  steps : ∀ i, step design (act i) (σ i) = some (σ (i + 1))

/-- Weak fairness that matters here: every device keeps polling. Nothing else is assumed:
no further writes, no restarts, no grace expiries are required to happen. -/
def Run.Fair {design : Design} (r : Run design D) : Prop :=
  ∀ d i, ∃ j, i ≤ j ∧ r.act j = .poll d

/-- Every device behind R2 at some point lists it later. -/
def Run.Delivers {design : Design} (r : Run design D) : Prop :=
  ∀ d i, (r.σ i).behind d = true → ∃ j, i ≤ j ∧ (r.σ j).behind d = false

/-! ## builtQuiet: proved, for any number of devices -/

def Inv (s : S D) : Prop :=
  (∀ d, s.behind d = true → s.cur d = true → s.pending = true) ∧
  (s.phase = .begun → s.pending = true)

omit [DecidableEq D] in
theorem inv_init : Inv (init : S D) := by simp [Inv, init]

theorem inv_step {a : Act D} {s t : S D} (h : Inv s) (hs : step .builtQuiet a s = some t) :
    Inv t := by
  obtain ⟨hJ, hK⟩ := h
  cases a with
  | begin =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    exact ⟨by simp, by simp⟩
  | write =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    rename_i hp
    exact ⟨fun _ _ _ => hK hp, by simp⟩
  | finish =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    exact ⟨by simp, by simp⟩
  | lose =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    exact ⟨hJ, by simp⟩
  | grace =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    rename_i hc
    refine ⟨by simp, fun hp => ?_⟩
    simp only at hp; simp [quietOk] at hc; simp_all
  | reset =>
    simp only [step] at hs; split at hs <;> simp at hs; subst hs
    rename_i hc
    refine ⟨by simp, fun hp => ?_⟩
    simp only at hp; simp [quietOk] at hc; simp_all
  | poll d =>
    simp only [step] at hs; split at hs <;> simp at hs <;> subst hs
    · exact ⟨hJ, hK⟩
    · refine ⟨?_, hK⟩
      intro x hb hc
      by_cases hx : x = d
      · subst hx; simp [set] at hb
      · simp [set, hx] at hb hc; exact hJ x hb hc

theorem inv_reach {s : S D} (h : Reach .builtQuiet s) : Inv s := by
  induction h with
  | init => exact inv_init
  | next _ _ hs ih => exact inv_step ih hs

theorem Run.reach {design : Design} (r : Run design D) (i : Nat) : Reach design (r.σ i) := by
  induction i with
  | zero => exact r.start
  | succ i ih => exact Reach.next _ ih (r.steps i)

/-- **Liveness, builtQuiet**: if every device keeps polling, every manifest reaches every
device. Proved for any number of devices and any (infinite) history. -/
theorem builtQuiet_delivers (r : Run .builtQuiet D) (hf : r.Fair) : r.Delivers := by
  intro d i _
  obtain ⟨j, hij, hj⟩ := hf d i
  have hstep := r.steps j
  rw [hj] at hstep
  have hinv := inv_reach (r.reach j)
  simp only [step] at hstep
  split at hstep
  · -- 304: then the device wasn't behind (the invariant), already at `j`.
    rename_i h304
    refine ⟨j, hij, ?_⟩
    cases hb : (r.σ j).behind d
    · rfl
    · have := hinv.1 d hb (by simp at h304; exact h304.1)
      simp at h304; simp [this] at h304
  · -- a full listing: not behind after it.
    refine ⟨j + 1, by omega, ?_⟩
    simp at hstep; rw [← hstep]; simp [set]

/-! ## Counterexamples: fair runs that never deliver (one device, `Unit`) -/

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

/-- A reachable state where the device is behind and its polls answer 304 forever gives a
fair run (it polls at every step) that never delivers. -/
theorem stuck_run {design : Design} {s : S Unit} (hr : Reach design s)
    (hloop : step design (.poll ()) s = some s) (hb : s.behind () = true) :
    ∃ r : Run design Unit, r.Fair ∧ ¬ r.Delivers := by
  refine ⟨⟨fun _ => s, fun _ => .poll (), hr, fun _ => hloop⟩, ?_, ?_⟩
  · intro d i; exact ⟨i, Nat.le_refl i, rfl⟩
  · intro h
    obtain ⟨j, _, hj⟩ := h () 0 hb
    simp [hb] at hj

/-- Stuck: behind, current, nothing pending, no change in flight. -/
def stuck (s : S Unit) : Bool := s.behind () && s.cur () && !s.pending && s.phase == .idle

/-- old: one fault. The device lists, a manifest is written, its end is lost. -/
def oldBug : List (Act Unit) := [.poll (), .begin, .write, .lose]

theorem old_stuck : (run .old oldBug init).map stuck = some true := by decide

/-- built: two faults. A change begins; the DO restarts (finishing it at once); the device
lists (the put hasn't landed: nothing new, and a fresh generation); the put lands; its end is
lost. `[.begin, .grace, .poll (), .write, .lose]` (a put slower than `PENDING_GRACE`) does
the same. -/
def builtBug : List (Act Unit) := [.begin, .reset, .poll (), .write, .lose]

theorem built_stuck : (run .built builtBug init).map stuck = some true := by decide

theorem built_slow_put_stuck :
    (run .built [.begin, .grace, .poll (), .write, .lose] init).map stuck = some true := by
  decide

theorem not_delivers_of_stuck {design : Design} {as : List (Act Unit)}
    (h : (run design as init).map stuck = some true) :
    ∃ r : Run design Unit, r.Fair ∧ ¬ r.Delivers := by
  cases hr : run design as init with
  | none => rw [hr] at h; simp at h
  | some s =>
    rw [hr] at h
    simp [stuck] at h
    obtain ⟨⟨⟨hb, hc⟩, hp⟩, hph⟩ := h
    refine stuck_run (run_reach .init hr) ?_ hb
    simp [step, hc, hp]

theorem old_fails : ∃ r : Run .old Unit, r.Fair ∧ ¬ r.Delivers := not_delivers_of_stuck old_stuck

theorem built_fails : ∃ r : Run .built Unit, r.Fair ∧ ¬ r.Delivers :=
  not_delivers_of_stuck built_stuck

/-! ## The checker's view (two devices): shortest path to a stuck device -/

def acts : List (Act Bool) := [.begin, .write, .finish, .lose, .grace, .reset, .poll false, .poll true]

def key (s : S Bool) : Phase × List Bool :=
  (s.phase, [s.pending, s.behind false, s.behind true, s.cur false, s.cur true])

/-- A device behind, whose polls answer 304, with nothing pending or in flight: with polls
the only fair actions, it stays so forever. -/
def stuck2 (s : S Bool) : Bool :=
  s.phase == .idle && !s.pending && [false, true].any (fun d => s.behind d && s.cur d)

def sys (design : Design) : Check.Sys (S Bool) (Act Bool) (Phase × List Bool) :=
  { init := [init], next := fun s => acts.filterMap fun a => (step design a s).map (a, ·), key }

end Manifests
