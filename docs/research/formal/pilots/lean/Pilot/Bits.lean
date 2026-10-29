import Std.Tactic.BVDecide

/-!
# A `bv_decide` probe (LeanSAT)

`reference.rs:338-340`: `is_continuation(byte) = byte & 0b1100_0000 == 0b1000_0000`. Stated
over `BitVec 8` and proved by bit-blasting to SAT (CaDiCaL ships with Lean), checked by an LRAT
certificate: the kind of goal Kani would take in area A's small functions (offsets, UTF-8
boundaries). Hand-written: nothing ties it to the Rust function except this comment.
-/

def isContinuation (b : BitVec 8) : Bool := b &&& 0xC0 == 0x80

theorem isContinuation_range (b : BitVec 8) :
    isContinuation b = (0x80 ≤ b && b < 0xC0) := by
  unfold isContinuation
  bv_decide

/-- `Bits::set` then `Bits::has` on one 64-bit word (`reference.rs:32-41`). -/
theorem set_has (w i j : BitVec 64) (hi : i < 64) (hj : j < 64) :
    ((w ||| ((1 : BitVec 64) <<< i)) >>> j) &&& 1 = 1 ↔ (i = j ∨ (w >>> j) &&& 1 = 1) := by
  bv_decide
