-- EXCERPT (trimmed by hand) of Aeneas output for the UNMODIFIED reference.rs.
-- Full file: 3149 lines (lean1/PileMergeRef.lean in ~/.cache/pile-formal/aeneas/work).
-- Shows: std items with no Aeneas model become axioms; `add` and `split_runs` lost their bodies.

/-- [core::iter::traits::iterator::Iterator::filter]:
    Source: '/rustc/library/core/src/iter/traits/iterator.rs', lines 966:4-969:38
    Name pattern: [core::iter::traits::iterator::Iterator::filter]
    Visibility: public -/
@[trait_default, rust_fun "core::iter::traits::iterator::Iterator::filter"]
axiom core.iter.traits.iterator.Iterator.filter.default
  {Self : Type _} {P : Type _} {Clause0_Item : Type _} (IteratorInst :
  core.iter.traits.iterator.Iterator Self Clause0_Item)
  (opsfunctionFnMutPTupleSharedClause0_ItemBoolInst : core.ops.function.FnMut P
  Clause0_Item Bool) :
  Self → P → Result (core.iter.adapters.filter.Filter Self P)

/-- [alloc::collections::btree::map::{alloc::collections::btree::map::BTreeMap<K, V, A>}::get]:
    Source: '/rustc/library/alloc/src/collections/btree/map.rs', lines 719:4-722:15
    Name pattern: [alloc::collections::btree::map::{alloc::collections::btree::map::BTreeMap<@K, @V, @A>}::get]
    Visibility: public -/
@[rust_fun
  "alloc::collections::btree::map::{alloc::collections::btree::map::BTreeMap<@K, @V, @A>}::get"]
axiom alloc.collections.btree.map.BTreeMap.get
  {K : Type _} {V : Type _} {A : Type _} {Q : Type _}
  (coreallocAllocatorCloneInst : core.alloc.AllocatorClone A)
  (coreborrowBorrowInst : core.borrow.Borrow K Q) (corecmpOrdInst :
  core.cmp.Ord K) (corecmpOrdInst1 : core.cmp.Ord Q) :
  alloc.collections.btree.map.BTreeMap K V A → Q → Result (Option V)

/-- [alloc::string::{alloc::string::String}::from_utf8]:
    Source: '/rustc/library/alloc/src/string.rs', lines 569:4-569:67
    Name pattern: [alloc::string::{alloc::string::String}::from_utf8]
    Visibility: public -/
@[rust_fun "alloc::string::{alloc::string::String}::from_utf8"]
axiom alloc.string.String.from_utf8
  :
  alloc.vec.Vec Std.U8 → Result (core.result.Result String
    alloc.string.FromUtf8Error)

/-- [pile_merge_ref::{pile_merge_ref::Writer}::is_valid]:
    Source: 'src/lib.rs', lines 15:4-17:5 -/
axiom Writer.is_valid : Writer → Result Bool

/-- [pile_merge_ref::reference::{pile_merge_ref::reference::Reference}::contains]:
    Source: 'src/reference.rs', lines 78:4-80:5
    Visibility: public -/
def reference.Reference.contains
  (self : reference.Reference) (id : EditId) : Result Bool := do
  alloc.collections.btree.map.BTreeMap.contains_key
    alloc.alloc.Global.Insts.CoreAllocAllocatorClone
    (core.borrow.Borrow.Blanket EditId) EditId.Insts.CoreCmpOrd
    EditId.Insts.CoreCmpOrd self.by_id id

/-- [pile_merge_ref::reference::{pile_merge_ref::reference::Reference}::visible]:
    Source: 'src/reference.rs', lines 252:4-260:5 -/
def reference.Reference.visible
  (self : reference.Reference) (seen : reference.Bits) :
  Result (alloc.vec.Vec Std.Usize)
  := do
  let i := alloc.vec.Vec.len self.order
  let f ←
    core.iter.traits.iterator.Iterator.filter.default
      (core.iter.traits.iterator.IteratorRange core.iter.range.StepUsize)
      reference.Reference.visible.closure.Insts.CoreOpsFunctionFnMutTupleShared2UsizeBool
      { start := 0#usize, «end» := i } (self, seen)
  core.iter.traits.iterator.Iterator.collect.default
    (core.iter.adapters.filter.Filter.Insts.CoreIterTraitsIteratorIterator
    (core.iter.traits.iterator.IteratorRange core.iter.range.StepUsize)
    reference.Reference.visible.closure.Insts.CoreOpsFunctionFnMutTupleShared2UsizeBool)
    (core.iter.traits.collect.FromIteratorVec Std.Usize) f

/-- [pile_merge_ref::reference::{pile_merge_ref::reference::Reference}::add]:
    Source: 'src/reference.rs', lines 84:4-206:5
    Visibility: public -/
axiom reference.Reference.add
  :
  reference.Reference → Edit → Result ((core.result.Result Bool Rejected)
    × reference.Reference)

-- (src/lib.rs 15:4-17:5 in the scratch crate = crates/pile-merge/src/lib.rs:37-39)

/-- [pile_merge_ref::reference::{pile_merge_ref::reference::Reference}::split_runs]:
    Source: 'src/reference.rs', lines 315:4-335:5
    Visibility: public -/
def reference.Reference.split_runs
  (self : reference.Reference) :
  Result (alloc.vec.Vec (EditId × EditId))
  := do
  sorry
