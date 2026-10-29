import Pilot.Check

/-!
# Benchmark 2: saving under power loss

One save of each new version `v` (versions 1, 2, 3, …; each text extends the one before) is a
fixed sequence of steps. The power can fail between any two of them, with these semantics:

* the log: records written but not flushed may be lost, kept, or torn; a torn tail is cut on
  open (`log.rs:905-909`, G3), so what survives is any prefix between the flushed length and
  the written length;
* a file's data not flushed may come back whole, partly, or as garbage (`torn`);
* a rename is atomic but not durable until the folder is flushed: after a power loss the name
  holds what it held at the last folder flush, or what it holds now.

The log holds `saved 0`, then per version `edit v`, `saved v`: with `k` records,
the last edit is `k / 2` and the last `saved` is `(k - 1) / 2`.

Recovery is pile's (`DocLog::open`, `crates/pile-core/src/log.rs:848-875`): a page equal to the
log's text, or to its last `saved`, gives the log's text (re-saved); any other page is taken as
an outside edit and becomes the text (`Recovery::External`/`Both`).

Properties after recovery:
* **acked**: no acknowledged version is lost;
* **mixed**: the page is a whole version, never a mix;
* **ahead** (G2): the page holds nothing the log can't reproduce;
* **flushed** (G1): no edit that reached the disk is lost from the text.
-/

namespace Save

inductive Op
  | append   -- write the `edit v` record
  | flushLog -- F_FULLFSYNC the log
  | writeTmp -- write the new text to a temp file
  | flushTmp -- F_FULLFSYNC the temp file
  | rename   -- swap it over the page
  | flushDir -- flush the folder
  | saveRec  -- write the `saved v` record
  | ack      -- tell the editor it's saved
  deriving DecidableEq, Repr, Hashable

/-- The sequence the benchmark asks for, with pile's `saved` record. -/
def correct : List Op :=
  [.append, .flushLog, .writeTmp, .flushTmp, .rename, .flushDir, .saveRec, .flushLog, .ack]

/-- What pile does today: `Doc::apply` writes the records without a flush (`doc.rs:497`),
`save::replace` writes, flushes and swaps the temp file and flushes the folder (`doc.rs:613`,
`save.rs:144-170`), then `saved` and the log's flush (`doc.rs:627-628`), then `Event::Saved`
(`writer.rs:282-284`). -/
def pileToday : List Op :=
  [.append, .writeTmp, .flushTmp, .rename, .flushDir, .saveRec, .flushLog, .ack]

/-- Injected bugs. -/
def ackEarly : List Op :=
  [.append, .ack, .flushLog, .writeTmp, .flushTmp, .rename, .flushDir, .saveRec, .flushLog]
def ackBeforeDirFlush : List Op :=
  [.append, .flushLog, .writeTmp, .flushTmp, .rename, .ack, .flushDir, .saveRec, .flushLog]
def recordBeforeDirFlush : List Op :=
  [.append, .flushLog, .writeTmp, .flushTmp, .rename, .saveRec, .flushLog, .flushDir, .ack]
def noTmpFlush : List Op :=
  [.append, .flushLog, .writeTmp, .rename, .flushDir, .saveRec, .flushLog, .ack]

structure S where
  /-- The next step of the current save. -/
  pc : Nat
  /-- The version being saved. -/
  v : Nat
  /-- Log records written, and flushed. -/
  logW : Nat
  logD : Nat
  /-- The temp file: its version, whether its data is flushed. -/
  tmp : Option (Nat × Bool)
  /-- What the page's name points at now, and as of the last folder flush (version, flushed). -/
  name : Nat × Bool
  nameD : Nat × Bool
  /-- The newest version acknowledged. -/
  acked : Nat
  deriving DecidableEq, Repr, Hashable

def init : S :=
  { pc := 0, v := 1, logW := 1, logD := 1, tmp := none, name := (0, true), nameD := (0, true),
    acked := 0 }

/-- Flushing version `v`'s data marks it wherever it is. -/
def fl (n : Nat × Bool) (v : Nat) : Nat × Bool := if n.1 = v then (v, true) else n

def exec (s : S) : Op → Option S
  | .append => some { s with logW := s.logW + 1 }
  | .flushLog => some { s with logD := s.logW }
  | .writeTmp => some { s with tmp := some (s.v, false) }
  | .flushTmp =>
    some { s with tmp := s.tmp.map (fl · s.v), name := fl s.name s.v, nameD := fl s.nameD s.v }
  | .rename => s.tmp.map fun t => { s with name := t, tmp := none }
  | .flushDir => some { s with nameD := s.name }
  | .saveRec => some { s with logW := s.logW + 1 }
  | .ack => some { s with acked := s.v }

def step (prog : List Op) (s : S) : Option S :=
  match prog[s.pc]? with
  | none => none
  | some op =>
    (exec s op).map fun t =>
      if s.pc + 1 = prog.length then { t with pc := 0, v := s.v + 1 } else { t with pc := s.pc + 1 }

inductive Reach (prog : List Op) : S → Prop
  | init : Reach prog init
  | next {s t : S} : Reach prog s → step prog s = some t → Reach prog t

/-! ## What a power loss can leave, and recovery -/

inductive Page
  | text (v : Nat)
  | torn
  deriving DecidableEq, Repr

def pageOf (n : Nat × Bool) : List Page := if n.2 then [.text n.1] else [.text n.1, .torn]

/-- What the page's name may hold after a power loss. -/
def pages (s : S) : List Page := pageOf s.name ++ pageOf s.nameD

/-- The text recovery makes from a log of `k` records and a page holding version `p`. -/
def recovered (k p : Nat) : Nat := if p = k / 2 ∨ p = (k - 1) / 2 then k / 2 else p

/-- Every property, after a power loss leaving `k` log records and `pg` under the name. -/
def Ok (s : S) (k : Nat) : Page → Prop
  | .torn => False
  | .text p =>
    s.acked ≤ recovered k p ∧ s.logD / 2 ≤ recovered k p ∧ p ≤ k / 2

instance (s : S) (k : Nat) (pg : Page) : Decidable (Ok s k pg) := by
  cases pg <;> unfold Ok <;> infer_instance

/-- Safe at `s`: whatever a power loss now leaves, recovery keeps every property. -/
def Safe (s : S) : Prop :=
  ∀ k pg, s.logD ≤ k → k ≤ s.logW → pg ∈ pages s → Ok s k pg

/-- Which properties fail, for the checker's report. -/
def broken (s : S) (k : Nat) : Page → List String
  | .torn => ["mixed: the page is neither the old nor the new text"]
  | .text p =>
    let t := recovered k p
    (if t < s.acked then [s!"acked: version {s.acked} was acknowledged, recovery gives {t}"] else []) ++
    (if t < s.logD / 2 then [s!"flushed: edit {s.logD / 2} was flushed, recovery gives {t}"] else []) ++
    (if p > k / 2 then [s!"ahead (G2): the page holds version {p}, the log only {k / 2}"] else [])

def crashes (s : S) : List (Nat × Page) :=
  (List.range (s.logW - s.logD + 1)).flatMap fun i => (pages s).map (s.logD + i, ·)

def bad (s : S) : Bool := crashes s |>.any fun (k, pg) => !decide (Ok s k pg)

/-! ## The correct sequence: safe for every number of saves and every crash point -/

/-- The states the correct sequence reaches: version `u + 1`, before step `pc`. -/
def canon (u pc : Nat) : S :=
  let base : S :=
    { pc, v := u + 1, logW := 2 * u + 1, logD := 2 * u + 1, tmp := none,
      name := (u, true), nameD := (u, true), acked := u }
  match pc with
  | 0 => base
  | 1 => { base with logW := 2 * u + 2 }
  | 2 => { base with logW := 2 * u + 2, logD := 2 * u + 2 }
  | 3 => { base with logW := 2 * u + 2, logD := 2 * u + 2, tmp := some (u + 1, false) }
  | 4 => { base with logW := 2 * u + 2, logD := 2 * u + 2, tmp := some (u + 1, true) }
  | 5 => { base with logW := 2 * u + 2, logD := 2 * u + 2, name := (u + 1, true) }
  | 6 => { base with logW := 2 * u + 2, logD := 2 * u + 2, name := (u + 1, true),
                     nameD := (u + 1, true) }
  | 7 => { base with logW := 2 * u + 3, logD := 2 * u + 2, name := (u + 1, true),
                     nameD := (u + 1, true) }
  | _ => { base with logW := 2 * u + 3, logD := 2 * u + 3, name := (u + 1, true),
                     nameD := (u + 1, true) }

theorem canon_step (u pc : Nat) (h : pc < 9) :
    step correct (canon u pc) = some (if pc = 8 then canon (u + 1) 0 else canon u (pc + 1)) := by
  have : pc = 0 ∨ pc = 1 ∨ pc = 2 ∨ pc = 3 ∨ pc = 4 ∨ pc = 5 ∨ pc = 6 ∨ pc = 7 ∨ pc = 8 := by
    omega
  rcases this with rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl <;>
    simp [step, canon, correct, exec, fl] <;> omega

theorem correct_canon {s : S} (h : Reach correct s) : ∃ u pc, pc < 9 ∧ s = canon u pc := by
  induction h with
  | init => exact ⟨0, 0, by omega, rfl⟩
  | next _ hs ih =>
    obtain ⟨u, pc, hpc, rfl⟩ := ih
    rw [canon_step u pc hpc] at hs
    simp at hs; subst hs
    by_cases h8 : pc = 8
    · exact ⟨u + 1, 0, by omega, by simp [h8]⟩
    · exact ⟨u, pc + 1, by omega, by simp [h8]⟩

theorem canon_safe (u pc : Nat) (h : pc < 9) : Safe (canon u pc) := by
  intro k pg h1 h2 hpg
  have : pc = 0 ∨ pc = 1 ∨ pc = 2 ∨ pc = 3 ∨ pc = 4 ∨ pc = 5 ∨ pc = 6 ∨ pc = 7 ∨ pc = 8 := by
    omega
  rcases this with rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl | rfl <;>
    simp [canon, pages, pageOf] at hpg h1 h2 ⊢ <;>
    rcases hpg with rfl | rfl <;> simp only [Ok, recovered] <;> split <;> omega

/-- **Benchmark 2, proved**: with the correct sequence, a power loss at any point of any
number of saves loses no acknowledged or flushed text, never leaves a mixed page, and never
leaves the page ahead of the log. -/
theorem correct_safe {s : S} (h : Reach correct s) : Safe s := by
  obtain ⟨u, pc, hpc, rfl⟩ := correct_canon h
  exact canon_safe u pc hpc

/-! ## The bugs: counterexamples checked by the kernel -/

def runN (prog : List Op) : Nat → S → Option S
  | 0, s => some s
  | n + 1, s => (step prog s).bind (runN prog n)

theorem runN_reach {prog : List Op} {n : Nat} {s t : S} (hs : Reach prog s)
    (h : runN prog n s = some t) : Reach prog t := by
  induction n generalizing s with
  | zero => simp [runN] at h; exact h ▸ hs
  | succ n ih =>
    simp only [runN] at h
    cases hstep : step prog s with
    | none => simp [hstep] at h
    | some u => rw [hstep] at h; exact ih (Reach.next hs hstep) h

theorem unsafe_of {prog : List Op} {n : Nat} {k : Nat} {pg : Page}
    (h : (runN prog n init).map (fun s => decide (s.logD ≤ k ∧ k ≤ s.logW ∧ pg ∈ pages s ∧
      ¬ Ok s k pg)) = some true) :
    ∃ s, Reach prog s ∧ ¬ Safe s := by
  cases hr : runN prog n init with
  | none => rw [hr] at h; simp at h
  | some s =>
    rw [hr] at h; simp at h
    obtain ⟨h1, h2, h3, h4⟩ := h
    exact ⟨s, runN_reach .init hr, fun hs => h4 (hs k pg h1 h2 h3)⟩

/-- Acknowledged before the log's flush: power lost after `ack`, the record lost. -/
theorem ackEarly_unsafe : ∃ s, Reach ackEarly s ∧ ¬ Safe s :=
  unsafe_of (n := 2) (k := 1) (pg := .text 0) (by decide)

/-- pile today: the page is swapped and the folder flushed before the log's flush; power lost
then, the records lost: the page holds version 1, the log only 0. Recovery takes the page as
an outside edit (`log.rs:866`), so the text survives, attributed to another app. -/
theorem pileToday_unsafe : ∃ s, Reach pileToday s ∧ ¬ Safe s :=
  unsafe_of (n := 5) (k := 1) (pg := .text 1) (by decide)

/-- The `saved` record flushed before the folder: the rename lost, the page is version 0, the
log says 1 was saved, so the old page is taken as an outside edit over the flushed edit. -/
theorem recordBeforeDirFlush_unsafe : ∃ s, Reach recordBeforeDirFlush s ∧ ¬ Safe s :=
  unsafe_of (n := 7) (k := 3) (pg := .text 0) (by decide)

/-- The temp file never flushed: renamed in and the folder flushed, its data lost. -/
theorem noTmpFlush_unsafe : ∃ s, Reach noTmpFlush s ∧ ¬ Safe s :=
  unsafe_of (n := 5) (k := 2) (pg := .torn) (by decide)

/-! ## The checker's view, three saves deep -/

def sys (prog : List Op) (saves : Nat) : Check.Sys S Op S :=
  { init := [init]
    next := fun s => match prog[s.pc]?, step prog s with
      | some op, some t => if t.v ≤ saves + 1 then [(op, t)] else []
      | _, _ => []
    key := id }

end Save
