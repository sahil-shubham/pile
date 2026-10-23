//! CodeMirror 6's `state/test/test-change.ts`, ported, and its random tests as property tests (D3).

use proptest::prelude::*;

use super::*;

/// A description in CM6's test notation: `"5 0:2 5"`.
fn mk(spec: &str) -> ChangeDesc {
    let sections = spec
        .split_whitespace()
        .map(|part| match part.split_once(':') {
            Some((len, ins)) => (len.parse().unwrap(), ins.parse().unwrap()),
            None => (part.parse().unwrap(), KEEP),
        })
        .collect();
    ChangeDesc::from_sections(sections)
}

fn comp(specs: &[&str], result: &str) {
    let composed = specs.iter().map(|s| mk(s)).reduce(|a, b| a.compose(&b)).unwrap();
    assert_eq!(composed.to_string(), result, "composing {specs:?}");
}

#[test]
fn composes_unrelated_changes() {
    comp(&["5 0:2", "1 2:0 4"], "1 2:0 2 0:2");
}

#[test]
fn cancels_insertions_with_deletions() {
    comp(&["2 0:2 2", "2 2:0 2"], "4");
}

#[test]
fn joins_adjacent_insertions() {
    comp(&["2 0:2 2", "4 0:3 2"], "2 0:5 2");
}

#[test]
fn joins_adjacent_deletions() {
    comp(&["2 5:0", "1 1:0"], "1 6:0");
}

#[test]
fn a_delete_shadows_multiple_operations() {
    comp(&["2 2:0 0:3", "5:0"], "4:0");
}

#[test]
fn composes_empty_sets() {
    comp(&["", "0:8", "8:0", ""], "");
}

#[test]
fn joins_multiple_replaces() {
    comp(&["2 2:2 2:2 2", "1 2:2 2:2 2:2 1"], "1 6:6 1");
    comp(&["1 2:2 2:2 2:2 1", "2 2:2 2:2 2"], "1 6:6 1");
    comp(&["1 2:3 3:2 1", "2 3:1 2"], "1 5:3 1");
}

#[test]
fn composing_inconsistent_lengths_panics() {
    for (a, b) in [("2 0:2", "1 0:1"), ("2 0:2", "30 0:1"), ("2 2:0 0:3", "7:0")] {
        let result = std::panic::catch_unwind(|| mk(a).compose(&mk(b)));
        assert!(result.is_err(), "{a} then {b} should panic");
    }
}

fn over(a: &str, b: &str, result: &str) {
    assert_eq!(mk(a).map(&mk(b), false).to_string(), result, "{a} over {b}");
}

fn under(a: &str, b: &str, result: &str) {
    assert_eq!(mk(a).map(&mk(b), true).to_string(), result, "{a} under {b}");
}

#[test]
fn maps_over_insertions_and_deletions() {
    over("4 0:1", "0:3 4", "7 0:1");
    over("4 0:1", "2:0 2", "2 0:1");
}

#[test]
fn orders_insertions() {
    over("2 0:1 2", "2 0:1 2", "3 0:1 2");
    under("2 0:1 2", "2 0:1 2", "2 0:1 3");
}

#[test]
fn maps_a_deletion_over_an_overlapping_replace() {
    over("2 2:0", "2 1:2 1", "4 1:0");
    under("2 2:0", "2 1:2 1", "4 1:0");
}

#[test]
fn handles_changes_after() {
    over("0:1 2:0 8", "6 1:0 0:5 3", "0:1 2:0 12");
}

#[test]
fn joins_deletions() {
    over("5:0 2 3:0 2", "4 4:0 4", "6:0 2");
}

#[test]
fn keeps_insertions_in_deletions() {
    under("2 0:1 2", "4:0", "0:1");
    over("4 0:1 4", "2 4:0 2", "2 0:1 2");
}

#[test]
fn keeps_replacements() {
    over("2 2:2 2", "0:2 6", "4 2:2 2");
    over("2 2:2 2", "3:0 3", "1:2 2");
    over("1 4:4 1", "3 0:2 3", "1 2:4 2 2:0 1");
    over("1 4:4 1", "2 2:0 2", "1 2:4 1");
    over("2 2:2 2", "3 2:0 1", "2 1:2 1");
}

#[test]
fn does_not_join_replacements() {
    over("2:2 2 2:2", "2 2:0 2", "2:2 2:2");
}

#[test]
fn drops_duplicate_deletion() {
    under("2 2:0 2", "2 2:0 2", "4");
    over("2 2:0 2", "2 2:0 2", "4");
}

#[test]
fn handles_overlapping_replaces() {
    over("1 1:2 1", "1 1:1 1", "2 0:2 1");
    under("1 1:2 1", "1 1:1 1", "1 0:2 2");
    over("1 1:2 2", "1 2:1 1", "1 0:2 2");
    over("2 1:2 1", "1 2:1 1", "2 0:2 1");
    over("2:1 1", "1 2:2", "1:1 2");
    over("1 2:1", "2:2 1", "2 1:1");
}

/// CM6's `map` cases: `(from, to, opt)` where opt is an assoc (`-1`/`1`) or a track mode (`D`, `A`, `B`).
fn map(spec: &str, cases: &[(usize, Option<usize>, &str)]) {
    let set = mk(spec);
    for &(from, to, opt) in cases {
        let got = match opt {
            "D" => set.map_pos_tracked(from, Assoc::Before, Track::Del),
            "A" => set.map_pos_tracked(from, Assoc::Before, Track::After),
            "B" => set.map_pos_tracked(from, Assoc::Before, Track::Before),
            "1" => Some(set.map_pos(from, Assoc::After)),
            "" | "-1" => Some(set.map_pos(from, Assoc::Before)),
            other => panic!("bad case {other}"),
        };
        assert_eq!(got, to, "mapping {from} ({opt}) through {spec}");
    }
}

#[test]
fn maps_through_an_insertion() {
    map("4 0:2 4", &[(0, Some(0), ""), (4, Some(4), ""), (4, Some(6), "1"), (5, Some(7), ""), (8, Some(10), "")]);
}

#[test]
fn maps_through_a_deletion() {
    map(
        "4 4:0 4",
        &[
            (0, Some(0), ""),
            (4, Some(4), ""),
            (4, Some(4), "D"),
            (4, Some(4), "B"),
            (4, None, "A"),
            (5, Some(4), ""),
            (5, None, "D"),
            (5, None, "B"),
            (5, None, "A"),
            (7, Some(4), ""),
            (8, Some(4), ""),
            (8, Some(4), "D"),
            (8, None, "B"),
            (8, Some(4), "A"),
            (9, Some(5), ""),
            (12, Some(8), ""),
        ],
    );
}

#[test]
fn maps_through_multiple_insertions() {
    map(
        "0:2 2 0:2 2 0:2",
        &[(0, Some(0), ""), (0, Some(2), "1"), (1, Some(3), ""), (2, Some(4), ""), (2, Some(6), "1"), (3, Some(7), ""), (4, Some(8), ""), (4, Some(10), "1")],
    );
}

#[test]
fn maps_through_multiple_deletions() {
    let cases: Vec<_> = [0, 0, 0, 1, 2, 2, 2, 3, 4, 4, 4].iter().enumerate().map(|(from, &to)| (from, Some(to), "")).collect();
    map("2:0 2 2:0 2 2:0", &cases);
}

#[test]
fn maps_through_mixed_edits() {
    map(
        "2 0:2 2:0 0:2 2 2:0 0:2",
        &[
            (0, Some(0), ""),
            (2, Some(2), ""),
            (2, Some(4), "1"),
            (3, Some(4), ""),
            (4, Some(4), ""),
            (4, Some(6), "1"),
            (5, Some(7), ""),
            (6, Some(8), ""),
            (7, Some(8), ""),
            (8, Some(8), ""),
            (8, Some(10), "1"),
        ],
    );
}

#[test]
fn stays_on_its_own_side_of_replacements() {
    map(
        "2 2:2 2",
        &[
            (2, Some(2), "1"),
            (2, Some(2), "-1"),
            (2, Some(2), "D"),
            (2, Some(2), "B"),
            (2, None, "A"),
            (3, Some(2), "-1"),
            (3, Some(4), "1"),
            (3, None, "D"),
            (3, None, "B"),
            (3, None, "A"),
            (4, Some(4), "1"),
            (4, Some(4), "-1"),
            (4, Some(4), "D"),
            (4, None, "B"),
            (4, Some(4), "A"),
        ],
    );
}

#[test]
fn maps_through_insertions_around_replacements() {
    map("0:1 2:2 0:1", &[(0, Some(0), "-1"), (0, Some(1), "1"), (1, Some(1), "-1"), (1, Some(3), "1"), (2, Some(3), "-1"), (2, Some(4), "1")]);
}

#[test]
fn stays_in_between_replacements() {
    map("2:2 2:2", &[(2, Some(2), "-1"), (2, Some(2), "1")]);
}

#[test]
#[should_panic(expected = "out of range")]
fn mapping_past_the_end_panics() {
    mk("4 0:2 4").map_pos(9, Assoc::Before);
}

#[test]
fn creates_change_sets_from_edits_in_any_order() {
    assert_eq!(ChangeSet::of([Edit::insert(5, "hi")], 10).desc().to_string(), "5 0:2 5");
    assert_eq!(ChangeSet::of([Edit::delete(5..7)], 10).desc().to_string(), "5 2:0 3");
    let set = ChangeSet::of(
        [Edit::insert(5, "hi"), Edit::insert(5, "ok"), Edit::delete(0..3), Edit::delete(4..6), Edit::insert(8, "boo")],
        10,
    );
    assert_eq!(set.desc().to_string(), "3:0 1 1:0 0:4 1:0 2 0:3 2");
}

#[test]
fn an_empty_edit_list_is_an_empty_change() {
    let set = ChangeSet::of([], 10);
    assert!(set.is_empty());
    assert_eq!(set.len(), 10);
    assert!(ChangeSet::of([Edit::insert(3, "")], 10).is_empty());
    assert!(ChangeSet::empty(0).is_empty());
}

#[test]
#[should_panic(expected = "invalid edit")]
fn an_edit_past_the_end_panics() {
    ChangeSet::of([Edit::delete(8..11)], 10);
}

#[test]
#[should_panic(expected = "wrong length")]
fn applying_to_the_wrong_length_panics() {
    ChangeSet::of([Edit::insert(0, "x")], 3).apply(&Text::from_str("abcd"));
}

fn doc10() -> Text {
    Text::from_str("0123456789")
}

#[test]
fn applies_change_sets() {
    assert_eq!(ChangeSet::of([Edit::insert(2, "ok")], 10).apply(&doc10()), "01ok23456789");
    assert_eq!(ChangeSet::of([Edit::delete(1..9)], 10).apply(&doc10()), "09");
    assert_eq!(ChangeSet::of([Edit::delete(2..8), Edit::insert(1, "hi")], 10).apply(&doc10()), "0hi189");
}

#[test]
fn applies_composed_sets() {
    let a = ChangeSet::of([Edit::insert(8, "ABCD")], 10);
    let b = ChangeSet::of([Edit::delete(8..11)], 14);
    assert_eq!(a.compose(&b).apply(&doc10()), "01234567D89");
    let a = ChangeSet::of([Edit::insert(2, "hi"), Edit::insert(8, "ok")], 10);
    let b = ChangeSet::of([Edit::insert(4, "!"), Edit::delete(6..8), Edit::insert(12, "?")], 14);
    assert_eq!(a.compose(&b).apply(&doc10()), "01hi!2367ok?89");
}

#[test]
fn clips_inserted_strings_on_compose() {
    let a = ChangeSet::of([Edit::insert(2, "abc"), Edit::insert(4, "def")], 10);
    let b = ChangeSet::of([Edit::delete(4..8)], 16);
    assert_eq!(a.compose(&b).apply(&doc10()), "01abef456789");
}

#[test]
fn applies_mapped_sets() {
    let set0 = ChangeSet::of([Edit::insert(5, "hi"), Edit::delete(8..10)], 10);
    let set1 = ChangeSet::of([Edit::insert(10, "ok"), Edit::delete(6..7)], 10);
    assert_eq!(set0.compose(&set1.map(set0.desc(), false)).apply(&doc10()), "01234hi57ok");
}

#[test]
fn applies_inverted_sets() {
    let set0 = ChangeSet::of([Edit::insert(5, "hi"), Edit::delete(8..10)], 10);
    assert_eq!(set0.invert(&doc10()).apply(&set0.apply(&doc10())), doc10());
}

#[test]
fn iterates_changes_and_gaps() {
    let set = ChangeSet::of([Edit::insert(4, "ok"), Edit::delete(6..8)], 10);
    let changes: Vec<_> = set.changes(false).into_iter().map(|c| (c.from_a, c.to_a, c.from_b, c.to_b, c.inserted.to_string())).collect();
    assert_eq!(changes, [(4, 4, 4, 6, "ok".to_string()), (6, 8, 8, 8, String::new())]);
    assert_eq!(set.desc().gaps(), [(0, 0, 4), (4, 6, 2), (8, 8, 2)]);
}

#[test]
fn adjacent_changes_join_unless_individual() {
    let set = ChangeSet::of([Edit::replace(0..1, "ab"), Edit::replace(1..2, "cd")], 3);
    assert_eq!(set.desc().changed_ranges(false), [(0, 2, 0, 4)]);
    assert_eq!(set.desc().changed_ranges(true), [(0, 1, 0, 2), (1, 2, 2, 4)]);
    assert_eq!(set.changes(false)[0].inserted, "abcd");
}

#[test]
fn sequential_ops_are_what_the_edit_log_replays() {
    let doc = Text::from_str("one two three");
    let set = ChangeSet::of([Edit::replace(8..13, "3"), Edit::insert(0, ">> "), Edit::delete(3..4)], doc.len());
    let ops = set.iter_sequential();
    assert_eq!(ops, [(0, 0, ">> ".to_string()), (6, 7, String::new()), (10, 15, "3".to_string())]);
    let mut replayed = doc.to_string();
    for (from, to, insert) in ops {
        replayed.replace_range(from..to, &insert);
    }
    assert_eq!(replayed, set.apply(&doc).to_string());
}

#[test]
fn touches_range() {
    let set = mk("2 2:1 4");
    assert_eq!(set.touches_range(0, 1), Touch::No);
    assert_eq!(set.touches_range(0, 2), Touch::Yes);
    assert_eq!(set.touches_range(4, 6), Touch::Yes);
    assert_eq!(set.touches_range(3, 3), Touch::Cover);
    assert_eq!(set.touches_range(5, 6), Touch::No);
}

#[test]
fn filter_suppresses_changes_inside_ranges() {
    let doc = doc10();
    let set = ChangeSet::of([Edit::insert(1, "a"), Edit::delete(4..6), Edit::replace(8..9, "z")], 10);
    let (kept, filtered) = set.filter(&[(3, 7)]);
    assert_eq!(kept.apply(&doc), "0a1234567z9");
    assert_eq!(filtered.to_string(), "4 2:0 4");
}

#[test]
fn inserted_text_is_stored_verbatim() {
    let doc = Text::from_str("a\nb");
    let set = ChangeSet::of([Edit::insert(1, "\r\n\r")], 3);
    assert_eq!(set.apply(&doc), "a\r\n\r\nb");
}

// --- Property tests: CM6's random tests, over documents with multi-byte chars and CRLF. ---

const ALPHABET: &[&str] = &["a", "b", "é", "😀", "\n", "\r\n", " "];

fn doc_strategy(max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(ALPHABET), 0..max).prop_map(|parts| parts.concat())
}

/// A raw edit: positions as fractions of the document, snapped to char boundaries when resolved.
#[derive(Clone, Debug)]
struct RawEdit {
    from: f64,
    len: usize,
    insert: String,
}

fn raw_edit() -> impl Strategy<Value = RawEdit> {
    (0.0..=1.0f64, prop_oneof![Just(0usize), 1usize..6], prop_oneof![Just(String::new()), doc_strategy(4)])
        .prop_map(|(from, len, insert)| RawEdit { from, len, insert })
}

fn raw_edits(max: usize) -> impl Strategy<Value = Vec<RawEdit>> {
    proptest::collection::vec(raw_edit(), 0..max)
}

fn floor(doc: &str, mut pos: usize) -> usize {
    pos = pos.min(doc.len());
    while !doc.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

fn resolve(doc: &str, raw: &[RawEdit]) -> Vec<Edit> {
    raw.iter()
        .map(|r| {
            let from = floor(doc, (r.from * doc.len() as f64) as usize);
            let mut to = (from + r.len).min(doc.len());
            while !doc.is_char_boundary(to) {
                to += 1;
            }
            Edit::replace(from..to, r.insert.as_str())
        })
        .collect()
}

fn set_of(doc: &str, raw: &[RawEdit]) -> ChangeSet {
    ChangeSet::of(resolve(doc, raw), doc.len())
}

/// Every position a change can produce is in the new document and on a char boundary there.
fn assert_positions_valid(set: &ChangeSet, old: &str) {
    let new = set.apply(&Text::from_str(old)).to_string();
    for pos in (0..=old.len()).filter(|&p| old.is_char_boundary(p)) {
        for assoc in [Assoc::Before, Assoc::After] {
            let mapped = set.desc().map_pos(pos, assoc);
            assert!(mapped <= new.len() && new.is_char_boundary(mapped), "{pos} mapped to {mapped} in {new:?}");
        }
    }
}

proptest! {
    #![proptest_config(crate::proptest_config(2000))]

    #[test]
    fn mapping_before_equals_mapping_the_other_after(doc in doc_strategy(20), a in raw_edits(8), b in raw_edits(8)) {
        let set_a = set_of(&doc, &a);
        let set_b = set_of(&doc, &b);
        let text = Text::from_str(&doc);
        let ab = set_a.compose(&set_b.map(set_a.desc(), false));
        let ba = set_b.compose(&set_a.map(set_b.desc(), true));
        prop_assert_eq!(ab.apply(&text).to_string(), ba.apply(&text).to_string());
        prop_assert_eq!(ab.desc().map(set_a.desc(), false).len(), set_a.new_len());
    }

    #[test]
    fn mapping_converges_through_multiple_changes(doc in doc_strategy(20), a in raw_edits(6), b in raw_edits(6), c in raw_edits(6)) {
        let text = Text::from_str(&doc);
        let set_a = set_of(&doc, &a);
        let after_a = set_a.apply(&text).to_string();
        let set_b = set_of(&after_a, &b);
        let set_c = set_of(&doc, &c);
        let c_a = set_c.map(set_a.desc(), false);
        let c_ab = c_a.map(set_b.desc(), false);
        let a_c = set_a.map(set_c.desc(), true);
        let b_ca = set_b.map(c_a.desc(), true);
        prop_assert_eq!(
            set_a.compose(&set_b).compose(&c_ab).apply(&text).to_string(),
            set_c.compose(&a_c).compose(&b_ca).apply(&text).to_string()
        );
    }

    #[test]
    fn compose_equals_sequential_apply(doc in doc_strategy(20), a in raw_edits(6), b in raw_edits(6)) {
        let text = Text::from_str(&doc);
        let set_a = set_of(&doc, &a);
        let after_a = set_a.apply(&text);
        let set_b = set_of(&after_a.to_string(), &b);
        let composed = set_a.compose(&set_b);
        prop_assert_eq!(set_b.apply(&after_a).to_string(), composed.apply(&text).to_string());
        prop_assert_eq!(composed.desc().clone(), set_a.desc().compose(set_b.desc()));
    }

    #[test]
    fn compose_is_associative(doc in doc_strategy(20), a in raw_edits(6), b in raw_edits(6), c in raw_edits(6)) {
        let text = Text::from_str(&doc);
        let set_a = set_of(&doc, &a);
        let after_a = set_a.apply(&text).to_string();
        let set_b = set_of(&after_a, &b);
        let after_b = set_b.apply(&Text::from_str(&after_a)).to_string();
        let set_c = set_of(&after_b, &c);
        let left = set_a.compose(&set_b).compose(&set_c);
        let right = set_a.compose(&set_b.compose(&set_c));
        prop_assert_eq!(left.apply(&text).to_string(), right.apply(&text).to_string());
    }

    #[test]
    fn edits_apply_like_string_edits_and_invert(doc in doc_strategy(30), steps in proptest::collection::vec(raw_edit(), 1..30)) {
        let start = Text::from_str(&doc);
        let mut text = start.clone();
        let mut expected = doc.clone();
        let mut all = ChangeSet::empty(doc.len());
        let mut inverses = Vec::new();
        for step in &steps {
            let edit = resolve(&expected, std::slice::from_ref(step)).remove(0);
            expected.replace_range(edit.from..edit.to, &edit.insert.to_string());
            let set = ChangeSet::of([edit], text.len());
            assert_positions_valid(&set, &text.to_string());
            inverses.push(set.invert(&text));
            all = all.compose(&set);
            text = set.apply(&text);
            prop_assert_eq!(text.to_string(), expected.clone());
        }
        prop_assert_eq!(all.apply(&start).to_string(), expected.clone());
        prop_assert_eq!(all.invert(&start).apply(&text).to_string(), doc.clone());
        for inverse in inverses.iter().rev() {
            text = inverse.apply(&text);
        }
        prop_assert_eq!(text.to_string(), doc);
    }

    #[test]
    fn mapped_positions_are_in_bounds_and_on_char_boundaries(doc in doc_strategy(20), a in raw_edits(8)) {
        let set = set_of(&doc, &a);
        assert_positions_valid(&set, &doc);
    }

    #[test]
    fn sequential_ops_replay_to_the_same_document(doc in doc_strategy(20), a in raw_edits(8)) {
        let set = set_of(&doc, &a);
        let mut replayed = doc.clone();
        for (from, to, insert) in set.iter_sequential() {
            replayed.replace_range(from..to, &insert);
        }
        prop_assert_eq!(replayed, set.apply(&Text::from_str(&doc)).to_string());
    }

    #[test]
    fn untouched_bytes_never_change(doc in doc_strategy(30), a in raw_edits(4)) {
        // I1: outside the changed ranges, the new document is the old one's bytes, shifted.
        let set = set_of(&doc, &a);
        let new = set.apply(&Text::from_str(&doc)).to_string();
        for (pos_a, pos_b, len) in set.desc().gaps() {
            prop_assert_eq!(&doc[pos_a..pos_a + len], &new[pos_b..pos_b + len]);
        }
    }
}
