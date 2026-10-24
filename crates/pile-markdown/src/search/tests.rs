//! Find and replace (`e7/modes-find.md` §3.10 #1–#9).

// Expected matches are written as arrays of ranges.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;
use std::sync::Arc;

use super::*;
use crate::decoration::ViewMode;
use crate::selection::Selection;
use crate::state::Config;
use crate::text::Text;
use crate::transaction::{HistoryPolicy, Input, Isolate, TransactionSpec, UserEvent};

fn state_with(doc: &str, config: Config) -> EditorState {
    EditorState::new(Text::from_str(doc), Arc::new(config))
}

fn page(doc: &str) -> EditorState {
    state_with(doc, Config::default())
}

fn source(doc: &str) -> EditorState {
    state_with(doc, Config { mode: ViewMode::Source, ..Config::default() })
}

fn joined(doc: &str) -> EditorState {
    state_with(doc, Config { line_breaks: LineBreaks::Joined, ..Config::default() })
}

fn matches(state: &EditorState, query: &SearchQuery) -> Vec<Match> {
    let matcher = Matcher::for_state(query, state).expect("a valid query");
    SearchIndex::new(state).matches(&matcher).collect()
}

/// Each match's source range, with `h` after a hidden one.
fn found(state: &EditorState, query: &SearchQuery) -> Vec<(Range<usize>, bool)> {
    matches(state, query).into_iter().map(|m| (m.range, m.hidden)).collect()
}

fn ranges(state: &EditorState, query: &str) -> Vec<Range<usize>> {
    matches(state, &SearchQuery::new(query)).into_iter().map(|m| m.range).collect()
}

fn with(text: &str, f: impl FnOnce(&mut SearchQuery)) -> SearchQuery {
    let mut q = SearchQuery::new(text);
    f(&mut q);
    q
}

/// The document after replacing every match of `query` with `replacement`.
fn replaced(state: &EditorState, query: &SearchQuery, replacement: &str) -> String {
    let matcher = Matcher::for_state(query, state).expect("a valid query");
    match replace_all(state, &SearchIndex::new(state), &matcher, replacement) {
        Some(spec) => state.update(spec).state().doc().to_string(),
        None => state.doc().to_string(),
    }
}

// --- #1 Through markers ---

#[test]
fn markers_are_transparent_on_the_page() {
    assert_eq!(ranges(&page("**bold** text"), "bold text"), [2..13]);
    assert_eq!(ranges(&page("bo**ld**"), "bold"), [0..6]);
    assert_eq!(ranges(&page("**bold** text"), "**"), [] as [Range<usize>; 0]);
    assert_eq!(ranges(&source("**bold** text"), "**"), [0..2, 6..8]);
    assert_eq!(ranges(&source("**bold** text"), "bold text"), [] as [Range<usize>; 0]);
    // The note's measured case.
    let doc = "Some **bold** text and [a link](https://example.com/bold) here.";
    assert_eq!(ranges(&page(doc), "bold text"), [7..18]);
    assert_eq!(found(&page(doc), &SearchQuery::new("bold")), [(7..11, false), (52..56, true)]);
}

// --- #2 Hidden content ---

#[test]
fn hidden_content_is_searched_as_its_own_pieces() {
    let state = page("[docs](https://x/docs)");
    let all = matches(&state, &SearchQuery::new("docs"));
    assert_eq!(all.iter().map(|m| (m.range.clone(), m.hidden)).collect::<Vec<_>>(), [(1..5, false), (17..21, true)]);
    assert_eq!(all[1].owner, Some(0..22), "drawn on the link");
    assert_eq!(found(&page("a $x^2$ b"), &SearchQuery::new("x^2")), [(3..6, true)]);
    assert_eq!(found(&page("a $$x\ny$$ b"), &with("x\ny", |q| q.regex = true)), [(4..7, true)]);
    assert_eq!(ranges(&page("a $x$ b"), "a b"), [] as [Range<usize>; 0], "a formula is U+FFFC");
    assert_eq!(ranges(&page("a $x$ b"), "a \u{FFFC} b"), [0..7]);
    assert_eq!(found(&page("```math\nx^2\n```\n"), &SearchQuery::new("x^2")), [(8..11, true)]);
    assert_eq!(ranges(&page("```math\nx^2\n```\n"), "math"), [] as [Range<usize>; 0]);
    assert_eq!(found(&page("![alt](pic.png \"title\")"), &SearchQuery::new("title")), [(16..21, true)]);
    assert_eq!(found(&page("[x]: http://y\n\npara [x]\n"), &SearchQuery::new("http")), [(5..9, false)], "a definition shows");
}

// --- #3 Boundaries ---

#[test]
fn matches_stay_inside_blocks_cells_and_pieces() {
    let regex = |t: &str| with(t, |q| q.regex = true);
    assert!(found(&page("one\n\ntwo\n"), &regex(r"one\s+two")).is_empty(), "across blocks");
    assert!(found(&page("- one\n- two\n"), &regex(r"one\s+two")).is_empty(), "across list items");
    assert!(found(&page("> one\n>\n> two\n"), &regex(r"one\s+two")).is_empty(), "across a quote's paragraphs");
    let table = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    assert!(ranges(&page(table), "a b").is_empty(), "across cells");
    assert_eq!(ranges(&page(table), "a"), [2..3]);
    assert!(ranges(&page(table), "-").is_empty(), "the delimiter row");
    assert!(ranges(&page(table), "|").is_empty(), "pipes");
    assert!(ranges(&page("[ab](cd)"), "abcd").is_empty(), "visible into hidden");
    let fence = "```rust\ncode\n```\n";
    assert!(ranges(&page(fence), "rust").is_empty());
    assert!(ranges(&page(fence), "```").is_empty());
    assert_eq!(ranges(&page(fence), "code"), [8..12]);
    assert!(ranges(&page("Head\n===\n"), "=").is_empty(), "a setext underline");
    assert!(ranges(&page("- [ ] task\n"), "[ ]").is_empty(), "a task box");
    assert!(ranges(&page("# Head\n"), "#").is_empty(), "a heading's marker");
    // Line breaks as shown.
    assert_eq!(found(&page("one\ntwo\n"), &regex("one\ntwo")), [(0..7, false)]);
    assert!(ranges(&page("one\ntwo\n"), "one two").is_empty());
    assert_eq!(ranges(&joined("one\ntwo\n"), "one two"), [0..7]);
    assert_eq!(ranges(&joined("> foo \n>    bar\n"), "foo bar"), [2..15]);
    assert_eq!(found(&page("a<br>b\n"), &regex("a\nb")), [(0..6, false)], "a <br> mid-line breaks");
    assert_eq!(ranges(&page("- b\n  - c\n"), "b c"), [] as [Range<usize>; 0], "nested items are pieces of their own");
    assert_eq!(found(&page("```\na\n\nb\n```\n"), &regex("a\n\nb")), [(4..8, false)], "code keeps its blank lines");
}

// --- #4 Frontmatter ---

#[test]
fn a_folded_frontmatter_is_never_searched() {
    let own = || Config { own_frontmatter: Some(Arc::new(|_: &str| true)), ..Config::default() };
    let doc = "---\ntitle: secret\n---\n\nbody secret\n";
    let folded = state_with(doc, own());
    assert!(folded.fold().is_some());
    assert_eq!(ranges(&folded, "secret"), [28..34]);
    let source_folded = folded.reconfigure(Arc::new(Config { mode: ViewMode::Source, ..own() }));
    assert_eq!(ranges(&source_folded, "secret"), [28..34]);
    let open = EditorState::with_selection(Text::from_str(doc), Selection::cursor(6), Arc::new(own()));
    assert!(open.fold().is_none());
    assert_eq!(ranges(&open, "secret"), [11..17, 28..34]);
    assert!(ranges(&open, "---").is_empty(), "the delimiters are syntax");
    // Another tool's frontmatter shows, and is searched.
    assert_eq!(ranges(&page(doc), "secret"), [11..17, 28..34]);
    // Replacing all leaves a folded one alone.
    let matcher = Matcher::for_state(&SearchQuery::new("secret"), &folded).unwrap();
    let spec = replace_all(&folded, &SearchIndex::new(&folded), &matcher, "x").unwrap();
    assert_eq!(folded.update(spec).state().doc().to_string(), "---\ntitle: secret\n---\n\nbody x\n");
}

// --- #5 Folding ---

#[test]
fn case_folds_by_unicode_and_match_case_is_exact() {
    assert_eq!(ranges(&page("ÉCOLE école"), "école"), [0..6, 7..13]);
    assert_eq!(found(&page("ÉCOLE école"), &with("école", |q| q.match_case = true)), [(7..13, false)]);
    assert_eq!(ranges(&page("ΣΟΦΟΣ"), "σοφος").len(), 1, "final sigma");
    assert_eq!(found(&page("Bold bold"), &with("bold", |q| q.match_case = true)), [(5..9, false)]);
    let regex = with("BOLD", |q| q.regex = true);
    assert_eq!(found(&page("Bold bold"), &regex).len(), 2, "(?i) for a regex too");
}

#[test]
fn accents_fold_one_way() {
    let nfd = "cafe\u{301}";
    assert_eq!(ranges(&page("café"), "cafe"), [0..5]);
    assert_eq!(ranges(&page(nfd), "cafe"), [0..6], "the accent goes with its letter");
    assert!(ranges(&page("cafe"), "café").is_empty());
    assert_eq!(ranges(&page(nfd), "café"), [0..6], "canonical equivalence");
    assert_eq!(ranges(&page("café"), "cafe\u{301}"), [0..5]);
    assert_eq!(ranges(&page("Café"), "CAFÉ"), [0..5]);
    assert!(ranges(&page("cafè"), "café").is_empty(), "another accent");
    assert_eq!(ranges(&page("José Jose"), "jose"), [0..5, 6..10]);
    // Match Case: case and accents exact; canonical equivalence still holds.
    let exact = |t: &str| with(t, |q| q.match_case = true);
    assert!(found(&page("café"), &exact("cafe")).is_empty());
    assert_eq!(found(&page(nfd), &exact("café")), [(0..6, false)]);
    // The other behaviours.
    let ignored = |t: &str| with(t, |q| q.accents = Accents::Ignored);
    assert_eq!(found(&page("cafe"), &ignored("café")), [(0..4, false)]);
    let strict = |t: &str| with(t, |q| q.accents = Accents::Exact);
    assert!(found(&page("café"), &strict("cafe")).is_empty());
    assert_eq!(found(&page("CAFÉ"), &strict("café")), [(0..5, false)]);
    // Kana voicing marks are letters, not accents.
    assert!(ranges(&page("が"), "か").is_empty());
}

#[test]
fn whole_words_are_the_ones_option_arrow_stops_at() {
    let word = |t: &str| with(t, |q| q.whole_word = true);
    assert!(found(&page("foobar"), &word("foo")).is_empty());
    assert_eq!(found(&page("(foo)"), &word("foo")), [(1..4, false)]);
    assert_eq!(found(&page("foo bar foo"), &word("foo bar")), [(0..7, false)]);
    assert!(found(&page("foo_bar"), &word("foo")).is_empty());
    assert_eq!(found(&page("北京大学"), &word("京")), [(3..6, false)], "CJK: UAX #29 cuts ideographs apart");
    assert_eq!(found(&page("an écolé"), &word("ecole")), [(3..10, false)]);
    assert!(found(&page("a foobar foo"), &with("o+", |q| (q.regex, q.whole_word) = (true, true))).is_empty());
}

// --- #6 Regex ---

#[test]
fn regex_queries() {
    let regex = |t: &str| with(t, |q| q.regex = true);
    assert_eq!(found(&page("a 12 b 345"), &regex(r"\d+")), [(2..4, false), (7..10, false)]);
    assert_eq!(found(&page("ab\nb\n"), &regex("^b")), [(3..4, false)], "^ per line");
    assert_eq!(Matcher::for_state(&regex("("), &page("")).err().map(|e| matches!(e, SearchError::Regex(_))), Some(true));
    assert_eq!(Matcher::for_state(&SearchQuery::new(""), &page("")).err(), Some(SearchError::Empty));
    assert_eq!(found(&page("axxb"), &regex("x*")), [(1..3, false)], "empty matches skipped");
    assert_eq!(replaced(&page("me@home\n"), &regex(r"(\w+)@(?<host>\w+)"), "${host} at $1"), "home at me\n");
    assert_eq!(replaced(&page("**a1** b2\n"), &regex(r"[a-z](\d)"), "<$1>"), "**<1>** <2>\n");
}

// --- #7 The §3.4 table ---

#[test]
fn replacement_takes_the_first_characters_place_and_style() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("**bold**", "bold", "brave", "**brave**"),
        ("**bold** text", "bold text", "X", "**X**"),
        ("plain **bold**", "plain bold", "X", "X"),
        ("plain **bold**", "plain b", "X", "X**old**"),
        ("**bold text** more", "text more", "X", "**bold X**"),
        ("[a](url) b", "a b", "X", "[X](url)"),
        ("a [b](url)", "a b", "X", "X"),
        ("[docs](http://x)", "http://", "https://", "[docs](https://x)"),
        ("a &amp; b &#35; c", "b", "x", "a &amp; x &#35; c"),
        ("`code` x", "code", "", " x"),
        ("**bold**", "bold", "", ""),
        ("a \\* b", "*", "x", "a x b"),
        ("a $x$ b", "a \u{FFFC}", "y", "y b"),
        ("[ab](u)", "b", "", "[a](u)"),
        ("x ![alt](i.png) y", "alt", "", "x ![](i.png) y"),
        ("<https://a.b> c", "a.b", "c.d", "<https://c.d> c"),
    ];
    for (doc, find, with_text, want) in rows {
        assert_eq!(replaced(&page(doc), &SearchQuery::new(*find), with_text), *want, "{find:?} → {with_text:?} in {doc:?}");
    }
    assert_eq!(replaced(&joined("> foo\n> bar\n"), &SearchQuery::new("foo bar"), "X"), "> X\n");
    assert_eq!(replaced(&page("| a b |\n|---|\n"), &SearchQuery::new("a"), "x|y"), "| x\\|y b |\n|---|\n");
    assert_eq!(replaced(&page("| a | b |\n|---|---|\n"), &SearchQuery::new("a"), "x\ny"), "| x y | b |\n|---|---|\n");
    assert_eq!(replaced(&page("a | b\n--|--\n1 | 2\n"), &SearchQuery::new("a"), ""), "| | b\n--|--\n1 | 2\n", "an emptied first cell keeps its pipe");
    assert_eq!(replaced(&page("# Head\n"), &SearchQuery::new("Head"), "a\nb"), "# Head\n", "a heading takes no line break");
    assert_eq!(replaced(&page("text\n"), &SearchQuery::new("text"), "a\nb"), "a\nb\n");
    // Source mode replaces bytes.
    assert_eq!(replaced(&source("**bold** text\n"), &SearchQuery::new("**"), "_"), "_bold_ text\n");
}

#[test]
fn replace_one_takes_the_matches_it_is_given() {
    let state = page("one two one\n");
    let matcher = Matcher::for_state(&SearchQuery::new("one"), &state).unwrap();
    let spec = replace(&state, &matcher, &[8..11], "1").unwrap();
    assert_eq!(spec.origin.user_event, Some(UserEvent::Input(Input::Replace)));
    assert_eq!(state.update(spec).state().doc().to_string(), "one two 1\n");
    assert!(replace(&state, &matcher, &[4..7], "1").is_none(), "not a match");
    let read_only = state.reconfigure(Arc::new(Config { read_only: true, ..Config::default() }));
    assert!(replace(&read_only, &matcher, &[8..11], "1").is_none());
}

// --- #8 Replace all ---

#[test]
fn replace_all_is_one_undo_step_and_never_recursive() {
    let state = page("a a\n\n**a** [a](a)\n");
    let state = state.update(TransactionSpec::select(Selection::cursor(2))).state();
    let matcher = Matcher::for_state(&SearchQuery::new("a"), &state).unwrap();
    let spec = replace_all(&state, &SearchIndex::new(&state), &matcher, "aa").unwrap();
    assert_eq!(spec.origin.user_event, Some(UserEvent::Input(Input::Replace)));
    assert_eq!(spec.origin.history, HistoryPolicy::Isolate(Isolate::Full));
    let after = state.update(spec).state();
    assert_eq!(after.doc().to_string(), "aa aa\n\n**aa** [aa](aa)\n");
    let undone = crate::history::undo(&after).unwrap().state();
    assert_eq!(undone.doc().to_string(), state.doc().to_string());
    assert_eq!(undone.selection(), state.selection());
    assert!(crate::history::undo(&undone).is_none(), "one step");
}

#[test]
fn a_match_in_an_emptied_links_address_goes_with_the_link() {
    // "a b" empties the link, and takes its destination with it; the hit in the destination is dropped.
    let state = page("a [b](b)\n");
    let matcher = Matcher::for_state(&with("a b|b", |q| q.regex = true), &state).unwrap();
    let spec = replace_all(&state, &SearchIndex::new(&state), &matcher, "X").unwrap();
    assert_eq!(state.update(spec).state().doc().to_string(), "X\n");
}

#[test]
fn the_index_reuses_blocks_an_edit_leaves() {
    let state = page("one\n\ntwo\n\nthree\n");
    let index = SearchIndex::new(&state);
    let edited = state.update(TransactionSpec::edits([crate::change::Edit::insert(5, "x")])).state();
    let updated = index.update(&edited);
    let same = |a: &SearchIndex, b: &SearchIndex, i: usize| Arc::ptr_eq(&a.blocks[i].text, &b.blocks[i].text);
    assert!(same(&index, &updated, 0));
    assert!(!same(&index, &updated, 1));
    assert!(same(&index, &updated, 2));
    let matcher = Matcher::for_state(&SearchQuery::new("three"), &edited).unwrap();
    assert_eq!(updated.matches(&matcher).map(|m| m.range).collect::<Vec<_>>(), [11..16]);
    assert_eq!(updated.matches_from(&matcher, 12).count(), 0);
    let source = edited.reconfigure(Arc::new(Config { mode: ViewMode::Source, ..Config::default() }));
    assert!(!same(&index, &index.update(&source), 0), "options changed: all rebuilt");
}

#[test]
fn an_equal_parse_with_other_bytes_is_indexed_again() {
    // The blank line's space belongs to the paragraph before; turning it into a tab re-emits that block with an
    // equal parse (its hash leaves trailing whitespace out) and the same length, but other bytes.
    let state = source("one\n\n \ntwo\n");
    let index = SearchIndex::new(&state);
    let edited = state.update(TransactionSpec::edits([crate::change::Edit::replace(5..6, "\t")])).state();
    let updated = index.update(&edited);
    let fresh = SearchIndex::new(&edited);
    assert!(!Arc::ptr_eq(&index.blocks[0].data, &updated.blocks[0].data) && index.blocks[0].data == updated.blocks[0].data, "the case under test");
    for query in [" ", "\t"] {
        let matcher = Matcher::for_state(&SearchQuery::new(query), &edited).unwrap();
        let ranges = |i: &SearchIndex| i.matches(&matcher).map(|m| m.range).collect::<Vec<_>>();
        assert_eq!(ranges(&updated), ranges(&fresh), "{query:?}");
    }
    let matcher = Matcher::for_state(&SearchQuery::new(" "), &edited).unwrap();
    assert!(replace_all(&edited, &updated, &matcher, "x").is_none(), "nothing left to replace");
}

#[test]
fn emptying_a_pipeless_rows_only_cell_keeps_both_pipes() {
    let state = page("a | b\n--|--\nx\n");
    let after = replaced(&state, &SearchQuery::new("x"), "");
    assert_eq!(after, "a | b\n--|--\n||\n");
    let after = page(&after);
    let table = crate::commands::table::Table::at(&after, 0).unwrap();
    assert_eq!(table.rows.len(), 3, "the row is still the table's");
    assert_eq!(replaced(&page("a | b\n--|--\nx | y\n"), &SearchQuery::new("y"), ""), "a | b\n--|--\nx | |\n", "a last cell");
}

#[test]
fn case_folds_by_unicode_simple_case_folding() {
    assert_eq!(ranges(&page("ſtar"), "STAR"), [0..5], "long s");
    assert_eq!(ranges(&page("star"), "ſtar"), [0..4]);
    assert_eq!(ranges(&page("\u{212A}elvin"), "kelvin"), [0..8], "the Kelvin sign");
    assert_eq!(ranges(&page("Straẞe"), "straße"), [0..8], "capital sharp s");
    assert_eq!(ranges(&page("ϐeta"), "βeta"), [0..5], "Greek beta symbol");
    assert_eq!(ranges(&page("ꭰ"), "Ꭰ").len(), 1, "Cherokee folds to its capitals");
    // One representative per class, the same as regex's `(?i)`, ASCII letters to their lowercase.
    for c in (0..0x1F000u32).filter_map(char::from_u32) {
        let f = fold::fold_case(c);
        assert_eq!(fold::fold_case(f), f, "{c:?}");
        if c.is_ascii() {
            assert_eq!(f, c.to_ascii_lowercase());
        } else if f != c {
            let same = regex::Regex::new(&format!("(?i)^{}$", regex::escape(&c.to_string()))).unwrap();
            assert!(same.is_match(&f.to_string()), "{c:?} folds to {f:?}, which (?i) doesn't match");
        }
    }
}

// --- #9 Properties over the corpus (D20) ---

mod corpus {
    use proptest::prelude::*;

    use super::*;
    use crate::commands::tests::corpus::DOCS;
    use crate::syntax::Syntax;

    fn config(modes: u8) -> Config {
        Config {
            line_breaks: if modes & 1 == 0 { LineBreaks::Shown } else { LineBreaks::Joined },
            mode: if modes & 2 == 0 { ViewMode::Page } else { ViewMode::Source },
            own_frontmatter: (modes & 4 != 0).then(|| Arc::new(|_: &str| true) as crate::state::OwnFrontmatter),
            ..Config::default()
        }
    }

    const REPLACEMENTS: &[&str] = &["", "X", "zz", "a b", "é", "x|y", "$1", "line\nbreak"];

    /// A query from the document's search text: a slice of a piece (so it matches at least once), or plain words.
    fn query_from(index: &SearchIndex, pick: usize, len: usize, flags: u8) -> SearchQuery {
        let pieces: Vec<&Piece> = index.blocks().flat_map(|(_, b)| b.pieces()).collect();
        let text = match pieces.get(pick % pieces.len().max(1)) {
            Some(piece) => {
                let t = piece.text();
                let at = (0..=t.len()).filter(|&i| t.is_char_boundary(i)).nth(pick % (t.chars().count() + 1)).unwrap_or(0);
                let end = (at..=t.len()).filter(|&i| t.is_char_boundary(i)).nth(1 + len % 8).unwrap_or(t.len());
                t[at..end].to_string()
            }
            None => "the".to_string(),
        };
        let text = if text.is_empty() { "e".to_string() } else { text };
        let regex = flags & 8 != 0;
        SearchQuery {
            text: if regex { regex::escape(&text) } else { text },
            regex,
            match_case: flags & 1 != 0,
            whole_word: flags & 2 != 0,
            accents: [Accents::Folded, Accents::Ignored, Accents::Exact][usize::from(flags >> 4) % 3],
        }
    }

    proptest! {
        #![proptest_config(crate::proptest_config(300))]

        /// The search text maps back exactly: each copied stretch is the source's bytes, stretches are in order,
        /// and every match's source range shows as what was matched.
        #[test]
        fn matches_map_back_to_what_was_matched(doc in 0usize..10_000, modes in 0u8..8, pick in 0usize..10_000, len in 0usize..64, flags in 0u8..64) {
            let docs = &*DOCS;
            let state = state_with(&docs[doc % docs.len()], config(modes));
            let index = SearchIndex::new(&state);
            let text = state.doc().to_string();
            for (start, block) in index.blocks() {
                for piece in block.pieces() {
                    let mut last = 0;
                    for seg in &piece.segs {
                        prop_assert!(seg.source.start >= last && seg.source.start < seg.source.end, "{:?} in {:?}", seg, piece.text());
                        last = seg.source.end;
                        if seg.copy {
                            prop_assert_eq!(&text[start + seg.source.start..start + seg.source.end], &piece.text()[seg.display.clone()]);
                        }
                    }
                }
            }
            let query = query_from(&index, pick, len, flags);
            let Ok(matcher) = Matcher::for_state(&query, &state) else { return Ok(()) };
            for m in index.matches(&matcher) {
                let (piece, display) = index.piece_of(&m).unwrap();
                let start = index.block_start(m.at.0);
                prop_assert_eq!(piece.display_text_of(m.range.start - start..m.range.end - start), &piece.text()[display.clone()], "{:?}", query);
                prop_assert!(m.range.start >= state.fold().map_or(0, |f| f.end));
            }
        }

        /// Replace-all over real documents in every mode: bytes outside the matches never change (I1); a match
        /// widens only over hidden syntax; the result's parse is exact (I9); one undo restores the document; and a
        /// span no replacement came near keeps its kind and its bytes.
        #[test]
        fn replace_all_changes_only_the_matches(doc in 0usize..10_000, modes in 0u8..8, pick in 0usize..10_000, len in 0usize..64, flags in 0u8..64, with in 0usize..REPLACEMENTS.len()) {
            let docs = &*DOCS;
            let state = state_with(&docs[doc % docs.len()], config(modes));
            let index = SearchIndex::new(&state);
            let query = query_from(&index, pick, len, flags);
            let Ok(matcher) = Matcher::for_state(&query, &state) else { return Ok(()) };
            let plans = replace::plan_all(&state, &index, &matcher, REPLACEMENTS[with]);
            // Widened only over what doesn't show: no visible byte lies between a match and its widened range.
            for plan in &plans {
                for side in [plan.extended.start..plan.range.start, plan.range.end..plan.extended.end].into_iter().filter(|s| !s.is_empty()) {
                    for (start, block) in index.blocks() {
                        for piece in block.pieces().iter().filter(|p| !p.is_hidden()) {
                            for seg in piece.segs.iter().filter(|s| s.copy) {
                                let (a, b) = (start + seg.source.start, start + seg.source.end);
                                prop_assert!(b <= side.start || a >= side.end, "visible {}..{} in the widening {:?} of {:?}", a, b, side, plan.range);
                            }
                        }
                    }
                }
            }
            let Some(spec) = replace_all(&state, &index, &matcher, REPLACEMENTS[with]) else { return Ok(()) };
            let tr = state.update(spec);
            let next = tr.state();
            let extended: Vec<Range<usize>> = plans.iter().map(|p| p.extended.clone()).collect();
            // Their union: adjacent edits come out as one changed range.
            let mut union: Vec<Range<usize>> = Vec::new();
            for e in &extended {
                match union.last_mut() {
                    Some(last) if e.start <= last.end => last.end = last.end.max(e.end),
                    _ => union.push(e.clone()),
                }
            }
            for (from, to, _, _) in tr.changes().desc().changed_ranges(true) {
                prop_assert!(union.iter().any(|e| e.start <= from && to <= e.end), "changed {}..{} outside {:?}", from, to, extended);
            }
            let shape = |s: &Syntax| s.blocks().map(|(st, b)| (st, b.len(), b.data().clone())).collect::<Vec<_>>();
            prop_assert_eq!(shape(next.syntax()), shape(&Syntax::parse(next.doc())));
            let undone = crate::history::undo(&next).unwrap().state();
            prop_assert_eq!(undone.doc().to_string(), state.doc().to_string());
            // Markers far from any replacement: a span whose bytes and neighbours no change touched is still there.
            if !state.config().shows_source() && !REPLACEMENTS[with].contains(['|', '$', '\n']) {
                let near = |r: &Range<usize>| extended.iter().any(|e| e.start <= r.end + 1 && r.start <= e.end + 1);
                let block_of = |pos: usize| state.syntax().block_at(pos).map(|(i, _, _)| i);
                let changed_blocks: Vec<usize> = extended.iter().filter_map(|e| block_of(e.start)).collect();
                // A changed definition changes the links that use it, anywhere.
                let defines = |i: &usize| state.syntax().block(*i).is_some_and(|(_, b)| b.spans().iter().any(|s| s.kind == crate::syntax::SpanKind::RefDef));
                if changed_blocks.iter().any(defines) {
                    return Ok(());
                }
                for (start, block) in state.syntax().blocks() {
                    // Only blocks no match was in (inside one, delimiter runs pair up anew) and that are still the same
                    // block after: a replacement is written verbatim, so one in raw HTML or code can end the block
                    // differently (an HTML comment left unclosed runs on), as typing it would.
                    if block_of(start).is_some_and(|i| changed_blocks.contains(&i)) {
                        continue;
                    }
                    let moved = tr.changes().desc().map_pos(start, crate::Assoc::After);
                    let same = next.syntax().block_at(moved).is_some_and(|(_, s, b)| s == moved && b.len() == block.len() && b.kind() == block.kind());
                    if !same {
                        continue;
                    }
                    for span in block.spans() {
                        let r = start + span.range.start..start + span.range.end;
                        if near(&r) {
                            continue;
                        }
                        let from = tr.changes().desc().map_pos(r.start, crate::Assoc::After);
                        let to = from + r.len();
                        let found = next.syntax().block_at(from).is_some_and(|(_, s, b)| {
                            b.spans().iter().any(|t| t.kind == span.kind && s + t.range.start == from && s + t.range.end == to)
                        });
                        prop_assert!(found, "{:?} at {:?} lost: {:?} → {:?} in {:?}", span.kind, r, query, REPLACEMENTS[with], state.doc().to_string());
                    }
                }
            }
        }
    }
}
