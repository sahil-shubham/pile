//! CodeMirror 6's `state/test/test-rangeset.ts`, the tests that apply to one flat set (`e2/rangeset.md` §7),
//! then pile's own.

use proptest::prelude::*;

use super::*;
use crate::change::{ChangeSet, Edit};

/// CM6's test value: start side 1 unless given, end side 1 for an empty range and -1 otherwise unless given.
#[derive(Clone, Debug, PartialEq)]
struct Value {
    start: i32,
    end: i32,
    point: bool,
    name: String,
}

impl RangeValue for Value {
    fn start_side(&self) -> i32 {
        self.start
    }
    fn end_side(&self) -> i32 {
        self.end
    }
    fn is_point(&self) -> bool {
        self.point
    }
}

fn mk_full(from: usize, to: usize, name: &str, start: Option<i32>, end: Option<i32>, point: bool) -> Entry<Value> {
    let empty = from == to;
    let value = Value {
        start: start.unwrap_or(1),
        end: end.unwrap_or(if empty { 1 } else { -1 }),
        point: empty || point,
        name: name.to_string(),
    };
    Entry { from, to, value }
}

fn mk(from: usize, to: usize, name: &str) -> Entry<Value> {
    mk_full(from, to, name, None, None, false)
}

fn mk_sides(from: usize, to: usize, start: i32, end: i32) -> Entry<Value> {
    mk_full(from, to, "", Some(start), Some(end), false)
}

fn set(entries: Vec<Entry<Value>>) -> RangeSet<Value> {
    RangeSet::of(entries)
}

/// CM6's `changeSet`: `(from, to, len)` inserts `len` x's at `from` and deletes `from..to`, on a 5100-byte doc.
fn changes(spec: &[(usize, usize, usize)]) -> ChangeDesc {
    let edits = spec.iter().map(|&(from, to, len)| Edit::replace(from..to, "x".repeat(len).as_str()));
    ChangeSet::of(edits, 5100).desc().clone()
}

fn positions(set: &RangeSet<Value>) -> Vec<(usize, usize)> {
    set.entries().iter().map(|e| (e.from, e.to)).collect()
}

#[test]
fn complains_about_misordered_ranges() {
    for entries in [vec![mk(8, 9, ""), mk(7, 10, "")], vec![mk_sides(1, 1, 1, 1), mk_sides(1, 1, -1, -1)]] {
        let result = std::panic::catch_unwind(|| {
            let mut builder = Builder::new();
            for e in entries {
                builder.add(e.from, e.to, e.value);
            }
        });
        let message = result.expect_err("should panic");
        let text = message.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.contains("sorted"), "{text}");
    }
    // Equal keys are fine.
    let mut builder = Builder::new();
    builder.add(1, 2, mk(1, 2, "").value);
    builder.add(1, 3, mk(1, 3, "").value);
    assert_eq!(builder.finish().len(), 2);
}

#[test]
#[should_panic(expected = "ends before it starts")]
fn a_range_ending_before_its_start_panics() {
    Builder::new().add(3, 2, mk(2, 3, "").value);
}

#[test]
fn of_sorts_stably() {
    let s = set(vec![mk(5, 6, "b"), mk(1, 2, "a"), mk(5, 7, "c")]);
    assert_eq!(s.entries().iter().map(|e| e.value.name.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
}

/// A set, the changes (from, to, inserted length), and the ranges expected after.
type MapCase = (Vec<Entry<Value>>, &'static [(usize, usize, usize)], &'static [(usize, usize)]);

#[test]
fn maps_through_changes() {
    let cases: &[MapCase] = &[
        // can map through changes
        (vec![mk(1, 1, ""), mk(4, 4, ""), mk(10, 10, "")], &[(0, 0, 1), (2, 3, 0), (8, 8, 20)], &[(2, 2), (4, 4), (30, 30)]),
        // takes inclusivity into account
        (vec![mk_sides(1, 2, -1, 1)], &[(1, 1, 2), (2, 2, 2)], &[(1, 6)]),
        // uses side to determine mapping of points
        (vec![mk_sides(1, 1, -1, -1), mk_sides(1, 1, 1, 1)], &[(1, 1, 2)], &[(1, 1), (3, 3)]),
        // defaults to exclusive on both sides
        (vec![mk(1, 2, "")], &[(1, 1, 2), (4, 4, 2)], &[(3, 4)]),
        // drops point ranges
        (vec![mk(1, 2, "")], &[(1, 2, 0), (1, 1, 1)], &[]),
        // drops ranges in deleted regions
        (vec![mk(1, 2, ""), mk(3, 3, "")], &[(0, 4, 0)], &[]),
        // shrinks ranges
        (vec![mk(2, 4, ""), mk(2, 8, ""), mk(6, 8, "")], &[(3, 7, 0)], &[(2, 3), (2, 4), (3, 4)]),
        // leaves point ranges on change boundaries
        (vec![mk(2, 2, ""), mk(4, 4, "")], &[(2, 4, 6)], &[(2, 2), (8, 8)]),
    ];
    for (entries, spec, expected) in cases {
        let mapped = set(entries.clone()).map(&changes(spec));
        assert_eq!(positions(&mapped), *expected, "{spec:?}");
    }
}

/// CM6's span test builder: `len=a/b` for a span, `[name]` (or `len=[name]`) for a point.
#[derive(Default)]
struct Spans(Vec<String>);

impl SpanVisitor<Value> for Spans {
    fn span(&mut self, from: usize, to: usize, active: &[&Value]) {
        let names: Vec<&str> =
            active.iter().filter(|v| !v.name.is_empty() || v.point).map(|v| if v.name.is_empty() { "POINT" } else { v.name.as_str() }).collect();
        let len = to - from;
        self.0.push(if names.is_empty() { len.to_string() } else { format!("{len}={}", names.join("/")) });
    }
    fn point(&mut self, from: usize, to: usize, value: &Value, _active: &[&Value]) {
        let name = if value.name.is_empty() { "ø".to_string() } else { format!("[{}]", value.name) };
        self.0.push(if to > from { format!("{}={name}", to - from) } else { name });
    }
}

fn spans(s: &RangeSet<Value>, from: usize, to: usize) -> String {
    let mut out = Spans::default();
    s.spans(from, to, &mut out);
    out.0.join(" ")
}

#[test]
fn separates_the_range_in_covering_spans() {
    let s = set(vec![mk(3, 8, "one"), mk(5, 8, "two"), mk(10, 12, "three")]);
    assert_eq!(spans(&s, 0, 15), "3 2=one 3=two/one 2 2=three 3");
}

#[test]
fn can_retrieve_a_limited_range() {
    let mut entries = vec![mk(0, 200, "wide")];
    for i in 0..100 {
        entries.push(mk(i * 2, i * 2 + 2, &format!("span{i}")));
    }
    let s = set(entries);
    let (start, end) = (20, 26);
    let mut expected = Vec::new();
    let mut pos = start;
    while pos < end {
        let step = if pos % 2 == 1 { 1 } else { 2 };
        expected.push(format!("{}=span{}/wide", end.min(pos + step) - pos, pos / 2));
        pos += step;
    }
    assert_eq!(spans(&s, start, end), expected.join(" "));
}

#[test]
fn does_not_get_confused_by_same_place_points() {
    let s = set(vec![mk(1, 1, "a"), mk(1, 1, "b"), mk(1, 1, "c")]);
    assert_eq!(spans(&s, 0, 2), "1 [a] [b] [c] 1");
}

#[test]
fn properly_resyncs_active_ranges_after_points() {
    let s = set(vec![
        mk(0, 20, "r1"),
        mk(1, 10, "r2"),
        mk_full(3, 12, "p", None, None, true),
        mk(4, 8, "r3"),
        mk(5, 20, "r4"),
    ]);
    assert_eq!(spans(&s, 0, 20), "1=r1 2=r2/r1 9=[p] 8=r4/r1");
}

#[test]
fn omits_points_covered_by_the_previous_point() {
    let s = set(vec![mk_full(0, 4, "", None, None, true), mk(1, 5, "a"), mk_full(2, 4, "", None, None, true)]);
    let mut out = Spans::default();
    s.spans(0, 10, &mut out);
    assert_eq!(out.0.iter().filter(|s| s.contains('ø')).count(), 1);
}

#[test]
fn puts_smaller_spans_inside_bigger_ones() {
    let s = set(vec![mk(0, 3, "x"), mk(0, 1, "a"), mk(1, 2, "b"), mk(2, 3, "c")]);
    assert_eq!(spans(&s, 0, 3), "1=a/x 1=b/x 1=c/x");
}

fn small_ranges() -> RangeSet<Value> {
    set((0..5000).map(|i| mk(i, i + 1 + (i % 4), "")).collect())
}

#[test]
fn iterates_over_a_subset() {
    let s = small_ranges();
    let mut count = 0;
    for e in s.iter_from(1000) {
        if e.from > 2000 {
            break;
        }
        assert_eq!(e.to, e.from + 1 + (e.from % 4));
        count += 1;
    }
    assert_eq!(count, 1003);
}

#[test]
fn between_iterates_over_touching_ranges() {
    let s = small_ranges();
    let found: Vec<_> = s.between(100, 200).collect();
    assert!(found.iter().all(|e| e.to >= 100 && e.from <= 200 && e.to == e.from + 1 + (e.from % 4)));
    assert_eq!(found.len(), 103);
}

#[test]
fn between_finds_a_zero_length_range() {
    let s = set(vec![mk(0, 0, "")]);
    assert_eq!(s.between(0, 0).map(|e| (e.from, e.to)).collect::<Vec<_>>(), [(0, 0)]);
}

// --- pile's own. ---

/// `**bold**`: a style over all of it, the markers hidden as points (`e2/rangeset.md` §6).
#[test]
fn spans_over_a_styled_span_with_hidden_markers() {
    let s = set(vec![mk(0, 8, "strong"), mk_full(0, 2, "hide", None, None, true), mk_full(6, 8, "hide", None, None, true)]);
    assert_eq!(spans(&s, 0, 8), "2=[hide] 4=strong 2=[hide]");
}

fn arb_entries() -> impl Strategy<Value = Vec<Entry<Value>>> {
    proptest::collection::vec((0usize..60, 0usize..12, prop_oneof![Just(-1), Just(1)], prop_oneof![Just(-1), Just(1)], any::<bool>()), 0..30)
        .prop_map(|raw| {
            raw.into_iter()
                .map(|(from, len, start, end, point)| mk_full(from, from + len, "", Some(start), Some(end), point))
                .collect()
        })
}

proptest! {
    #![proptest_config(crate::proptest_config(1000))]

    /// `between` equals a filter over every entry, on nested and overlapping ranges.
    #[test]
    fn between_matches_a_brute_force_filter(entries in arb_entries(), from in 0usize..80, len in 0usize..30) {
        let s = set(entries);
        let to = from + len;
        let fast: Vec<_> = s.between(from, to).map(|e| (e.from, e.to)).collect();
        let slow: Vec<_> = s.entries().iter().filter(|e| e.to >= from && e.from <= to).map(|e| (e.from, e.to)).collect();
        prop_assert_eq!(fast, slow);
    }

    /// Mapping a set equals mapping each range's ends on its own and applying the collapse rule.
    #[test]
    fn map_matches_mapping_each_range(entries in arb_entries(), edits in proptest::collection::vec((0usize..80, 0usize..6, 0usize..4), 0..4)) {
        let s = set(entries);
        let changes = ChangeSet::of(edits.iter().map(|&(from, del, ins)| Edit::replace(from..from + del, "y".repeat(ins).as_str())), 100);
        let mapped = s.map(changes.desc());
        prop_assert!(mapped.entries().windows(2).all(|w| start_key(&w[0]) <= start_key(&w[1])));
        let desc = changes.desc();
        // No change maps nothing, as in CM6 (`if (changes.empty) return this`).
        if desc.is_empty() {
            prop_assert_eq!(mapped, s);
            return Ok(());
        }
        let mut expected = Vec::new();
        for e in s.entries() {
            let (start, end) = (e.value.start_side(), e.value.end_side());
            let one = RangeSet::of(vec![e.clone()]).map(desc);
            let by_ends = if e.from == e.to {
                desc.map_pos_tracked(e.from, assoc(start), Track::Del).map(|at| (at, if start == end { at } else { desc.map_pos(e.from, assoc(end)) }))
            } else {
                Some((desc.map_pos(e.from, assoc(start)), desc.map_pos(e.to, assoc(end))))
            };
            let keep = by_ends.filter(|&(f, t)| f <= t && !(f == t && (end < start || (e.from != e.to && start > 0 && end <= 0))));
            prop_assert_eq!(positions(&one), keep.into_iter().collect::<Vec<_>>());
            expected.extend(keep);
        }
        let mut got = positions(&mapped);
        got.sort();
        expected.sort();
        prop_assert_eq!(got, expected);
    }
}
