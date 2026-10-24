//! Auto-pair, formatting, highlight, headings, links and pasting (`e2/structure.md` §5-7, D16; `e5/fold-source.md` §3).

use std::sync::Arc;

use super::*;
use crate::commands::tests::{marked, state_of};
use crate::state::Config;
use crate::text::Text;

#[track_caller]
fn run(before: &str, f: impl Fn(&EditorState) -> Option<TransactionSpec>, after: &str) {
    let state = state_of(before);
    let result = f(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
    assert_eq!(result, after, "{before:?}");
}

#[track_caller]
fn none(before: &str, f: impl Fn(&EditorState) -> Option<TransactionSpec>) {
    assert!(f(&state_of(before)).is_none(), "{before:?} should do nothing");
}

fn typed(c: &'static str) -> impl Fn(&EditorState) -> Option<TransactionSpec> {
    move |s| type_text(s, c, AutoPair::default())
}

#[test]
fn brackets_and_quotes_pair_by_typoras_rules() {
    // P1, P2.
    run("a ‸", typed("("), "a (‸)");
    run("a ‸ b", typed("["), "a [‸] b");
    run("‸)", typed("{"), "{‸})");
    none("‸word", typed("("));
    // P3.
    run("say ‸", typed("\""), "say \"‸\"");
    none("it‸", typed("'"));
    none("done.‸", typed("\""));
    // P4: step over.
    run("(a‸)", typed(")"), "(a)‸");
    run("\"a‸\"", typed("\""), "\"a\"‸");
    // P6: wrap a selection, which stays inside.
    run("a «beta» c", typed("("), "a («beta») c");
    run("«gamma»", typed("\""), "\"«gamma»\"");
    none("«a\nb»", typed("("));
    // Markdown symbols don't pair (off by default, P7).
    none("a ‸", typed("*"));
    // Off.
    assert!(type_text(&state_of("a ‸"), "(", AutoPair { brackets_and_quotes: false }).is_none());
}

#[test]
fn backspace_between_a_pair_deletes_both() {
    run("a (‸)", |s| backspace_pair(s, AutoPair::default()), "a ‸");
    run("[‸]x", |s| backspace_pair(s, AutoPair::default()), "‸x");
    none("(a‸)", |s| backspace_pair(s, AutoPair::default()));
    // A link's brackets are syntax, not a typed pair.
    none("[‸](url)", |s| backspace_pair(s, AutoPair::default()));
}

#[test]
fn format_toggles() {
    let bold = |s: &EditorState| toggle(s, Format::Strong);
    run("a «zeta» b", bold, "a **«zeta»** b");
    // Edge whitespace stays outside (`**zeta **` isn't bold); the selection is the wrapped text.
    run("a «zeta » b", bold, "a **«zeta»**  b");
    run("**ze‸ta**", bold, "ze‸ta");
    run("**«zeta»**", bold, "«zeta»");
    run("bold:‸", bold, "bold:**‸**");
    run("**‸**", bold, "‸");
    run("wo‸rd", bold, "**wo‸rd**");
    run("«a **b** c»", bold, "**«a b c»**");
    run("«one\n\ntwo»", bold, "**«one**\n\n**two»**");
    run("- «a\n- b»", bold, "- **«a**\n- **b»**");
    run("a «b» c", |s| toggle(s, Format::Emphasis), "a *«b»* c");
    run("a «b» c", |s| toggle(s, Format::Strike), "a ~~«b»~~ c");
    run("a «b» c", |s| toggle(s, Format::Code), "a `«b»` c");
    // Backticks inside: a longer fence, and a space where the text touches it.
    run("«a`b»", |s| toggle(s, Format::Code), "``«a`b»``");
    run("«`a»", |s| toggle(s, Format::Code), "`` «`a» ``");
    run("~~st‸ruck~~", |s| toggle(s, Format::Strike), "st‸ruck");
}

#[test]
fn highlight_in_a_colour_and_remove() {
    // pile's `highlight.rs` tests, as marker edits.
    let yellow = |s: &EditorState| highlight(s, Some(Colour::Yellow));
    let green = |s: &EditorState| highlight(s, Some(Colour::Green));
    run("a «word» b", yellow, "a «==word==» b");
    run("a «word» b", green, "a «<mark style=\"background: #BBFABBA6;\">word</mark>» b");
    run("a ==wo‸rd== b", green, "a «<mark style=\"background: #BBFABBA6;\">word</mark>» b");
    run("a ==wo‸rd== b", |s| highlight(s, None), "a «word» b");
    none("a ==wo‸rd== b", yellow);
    none("plain‸ text", |s| highlight(s, None));
    run("«x ==a== y»", yellow, "«==x a y==»");
    run("«one\n\ntwo»", yellow, "«==one==\n\n==two==»");
    run("- «a\n- b»", yellow, "- «==a==\n- ==b==»");
}

#[test]
fn a_selection_ending_at_a_paragraphs_start_leaves_that_paragraph_alone() {
    // Typora 1.5 "select range and make quote will include unselected paragraphs": a range that ends where the
    // next paragraph begins (a triple-click or ⇧↓ leaves it there) formats only what it covers.
    let doc = |state: &EditorState| state.doc().to_string();
    let after = |before: &str, f: &dyn Fn(&EditorState) -> Option<TransactionSpec>| {
        let state = state_of(before);
        doc(&state.update(f(&state).expect("formats")).state())
    };
    assert_eq!(after("«one\n\n»two", &|s| toggle(s, Format::Strong)), "**one**\n\ntwo");
    assert_eq!(after("«one\n»two\n\nthree", &|s| toggle(s, Format::Emphasis)), "*one*\ntwo\n\nthree");
    assert_eq!(after("- «a\n- »b", &|s| toggle(s, Format::Strike)), "- ~~a~~\n- b");
    assert_eq!(after("«one\n\n»two", &|s| highlight(s, Some(Colour::Yellow))), "==one==\n\ntwo");
}

#[test]
fn headings_by_number() {
    run("Ti‸tle", |s| set_heading(s, 2), "## Ti‸tle");
    run("## Ti‸tle", |s| set_heading(s, 2), "Ti‸tle");
    run("## Ti‸tle", |s| set_heading(s, 3), "### Ti‸tle");
    run("## Ti‸tle", |s| set_heading(s, 0), "Ti‸tle");
    run("> qu‸ote", |s| set_heading(s, 1), "> # qu‸ote");
    run("### a‸", |s| change_heading_level(s, true), "## a‸");
    run("###### a‸", |s| change_heading_level(s, false), "a‸");
    run("a‸", |s| change_heading_level(s, true), "###### a‸");
    none("# a‸", |s| change_heading_level(s, true));
    // Setext headings: 1 and 2 swap the underline; anything else takes it away.
    run("Ti‸tle\n===", |s| set_heading(s, 2), "Ti‸tle\n---");
    run("Ti‸tle\n===", |s| set_heading(s, 3), "### Ti‸tle");
    run("Ti‸tle\n---\n\nnext", |s| set_heading(s, 0), "Ti‸tle\n\nnext");
    run("Ti‸tle\n---\nnext", |s| set_heading(s, 2), "Ti‸tle\n\nnext");
    run("Ti‸tle\n---", |s| change_heading_level(s, true), "Ti‸tle\n===");
    none("a\nTi‸tle\n===", |s| set_heading(s, 4));
}

#[test]
fn command_k_makes_a_link() {
    run("see «docs» now", |s| link(s, Some("https://x.y")), "see [docs](https://x.y)‸ now");
    run("see «docs» now", |s| link(s, None), "see [docs](‸) now");
    run("see ‸ now", |s| link(s, None), "see [‸]() now");
}

#[test]
fn pasting_a_url() {
    let url = |s: &EditorState| paste(s, "https://x.y/a", false);
    run("see «docs» now", url, "see [docs](https://x.y/a)‸ now");
    run("see ‸ now", url, "see [https://x.y/a](https://x.y/a)‸ now");
    run("«a(b»", |s| paste(s, "https://x.y/(c", false), "[a(b](<https://x.y/(c>)‸");
    // As text instead: plain (⇧⌘V), not one URL, or where a link can't be written.
    run("see «docs» now", |s| paste(s, "https://x.y/a", true), "see https://x.y/a‸ now");
    run("see «docs» now", |s| paste(s, "not a url", false), "see not a url‸ now");
    run("see «https://old.z» now", url, "see https://x.y/a‸ now");
    run("«a\nb»", url, "https://x.y/a‸");
    run("`co‸de`", url, "`cohttps://x.y/a‸de`");
    run("[li‸nk](u)", url, "[lihttps://x.y/a‸nk](u)");
    run("```\nco‸de\n```", url, "```\ncohttps://x.y/a‸de\n```");
    run("| a‸ |\n|---|", url, "| ahttps://x.y/a‸ |\n|---|");
    run("**a «b** c»", url, "**a https://x.y/a‸");
}

// --- Pasting text: cleaning (row 102) and lines into a list item or quote (row 56). ---

#[test]
fn cleaning_strips_controls_and_keeps_invisible_text() {
    let lf = |text: &str| clean_paste(text, "\n").into_owned();
    assert_eq!(lf("a\0b\x07c\x7fd\u{85}e"), "abcde");
    assert_eq!(lf("\u{1}\u{8}\u{b}\u{c}\u{e}\u{1f}\u{80}\u{9f}"), "");
    assert_eq!(lf("a\tb"), "a\tb");
    // Joiners, zero-width and bidi controls, NBSP and the soft hyphen are text.
    for kept in [
        "👨\u{200d}👩\u{200d}👧\u{200d}👦",
        "می\u{200c}خواهم",
        "a\u{200b}b",
        "a\u{2060}b",
        "\u{202e}abc\u{202c} \u{2066}x\u{2069}\u{200e}\u{200f}",
        "a\u{a0}b\u{ad}c",
    ] {
        assert!(matches!(clean_paste(kept, "\n"), Cow::Borrowed(_)), "{kept:?}");
    }
    // A byte-order mark goes only from the paste's start.
    assert_eq!(lf("\u{feff}a\u{feff}b"), "a\u{feff}b");
}

#[test]
fn cleaning_writes_the_documents_own_line_breaks() {
    assert_eq!(clean_paste("a\r\nb\rc\nd", "\n"), "a\nb\nc\nd");
    assert_eq!(clean_paste("a\r\nb\rc\nd", "\r\n"), "a\r\nb\r\nc\r\nd");
    assert_eq!(clean_paste("a\r\nb\rc\nd", "\r"), "a\rb\rc\rd");
    assert_eq!(clean_paste("a\u{2028}b\u{2029}c", "\n"), "a\nb\nc");
    assert_eq!(clean_paste("a\r\n\rb", "\n"), "a\n\nb");
    assert_eq!(clean_paste("a\r", "\n"), "a\n");
    assert!(matches!(clean_paste("a\r\nb", "\r\n"), Cow::Borrowed(_)));
    assert!(matches!(clean_paste("a\nb", "\n"), Cow::Borrowed(_)));
}

#[test]
fn every_paste_and_drop_is_cleaned() {
    let pasted = |text: &'static str, plain: bool| move |s: &EditorState| paste(s, text, plain);
    run("one\r\ntwo‸", pasted("a\nb", false), "one\r\ntwoa\r\nb‸");
    run("one\ntwo‸", pasted("a\r\nb", false), "one\ntwoa\nb‸");
    run("x‸", pasted("a\0b", true), "xab‸");
    run("x‸", |s| drop_text(s, "a\u{7}b\u{2029}c"), "xab\nc‸");
    // Into a cell: cleaned, then its line breaks fold to a space.
    run("| a‸ |\n|---|", pasted("x\u{7}\r\ny", false), "| ax y‸ |\n|---|");
    // Nothing left, or read-only: nothing to do.
    none("x‸", pasted("\0\u{7f}", false));
    let read_only = EditorState::new(Text::from_str("x"), Arc::new(Config { read_only: true, ..Config::default() }));
    assert!(paste(&read_only, "a", false).is_none());
    // One undo step, tagged as what it was.
    let state = state_of("x‸");
    let spec = drop_text(&state, "a\nb").unwrap();
    assert_eq!(spec.origin.user_event, Some(UserEvent::Input(Input::Drop)));
    let spec = paste(&state, "a\nb", false).unwrap();
    assert_eq!(spec.origin.user_event, Some(UserEvent::Input(Input::Paste)));
    assert_eq!(spec.origin.history, HistoryPolicy::Isolate(Isolate::Full));
}

#[test]
fn pasted_lines_continue_the_list_item() {
    let pasted = |text: &'static str| move |s: &EditorState| paste(s, text, false);
    // Items: the first pasted marker goes, the rest are siblings, the line's rest after the paste.
    run("- ‸", pasted("- a\n- b"), "- a\n- b‸");
    run("- x‸", pasted("a\nb"), "- xa\n  b‸");
    run("- a‸cd", pasted("- x\n- y"), "- ax\n- y‸cd");
    run("- a‸cd", pasted("x\n"), "- ax\n  ‸cd");
    // Numbers count on from the item's; the items after keep theirs (the paste changes nothing else).
    run("1. ‸\n2. c", pasted("1. a\n2. b"), "1. a\n2. b‸\n2. c");
    run("9. ‸", pasted("- a\n- b"), "9. a\n10. b‸");
    // Tasks keep their own boxes.
    run("- [ ] ‸", pasted("- [ ] a\n- [x] b"), "- [ ] a\n- [x] b‸");
    run("- ‸", pasted("- [x] a\n- b"), "- [x] a\n- b‸");
    // Nesting: continuation at the nested content column; pasted nesting kept, rebased on the sibling.
    run("- p\n  - x‸", pasted("a\nb"), "- p\n  - xa\n    b‸");
    run("- ‸", pasted("- a\n  - n\n- b"), "- a\n  - n\n- b‸");
    run("1. ‸", pasted("- a\n  - n\n- b"), "1. a\n   - n\n2. b‸");
    // A different pasted marker still makes a sibling, with the list's own.
    run("- x‸", pasted("* y\n* z"), "- xy\n- z‸");
    // Quotes, and blank lines with no trailing spaces.
    run("> - ‸", pasted("a\n\nb"), "> - a\n>\n>   b‸");
    run("> ‸", pasted("- a\n  - n\n- b"), "> - a\n>   - n\n> - b‸");
    run("> q‸", pasted("a\nb"), "> qa\n> b‸");
    // A selection in the item is replaced, then the rule applies.
    run("- «xy»z", pasted("a\nb"), "- a\n  b‸z");
    // CRLF documents stay CRLF.
    run("- ‸\r\n", pasted("- a\n- b"), "- a\r\n- b‸\r\n");
}

#[test]
fn pasted_lines_go_in_as_they_are_elsewhere() {
    let pasted = |text: &'static str| move |s: &EditorState| paste(s, text, false);
    run("a‸", pasted("- x\n- y"), "a- x\n- y‸");
    run("- x‸", pasted("a"), "- xa‸");
    run("```\nco‸de\n```", pasted("a\n- b"), "```\ncoa\n- b‸de\n```");
    // In code inside an item, lines stay in the item and are otherwise the code's.
    run("- ```\n  co‸de\n  ```", pasted("a\n- b"), "- ```\n  coa\n  - b‸de\n  ```");
}

#[test]
fn pasting_lines_plainly_gives_the_same_bytes_and_one_undo_takes_it_back() {
    for before in ["- ‸", "- a‸cd", "> - ‸", "1. ‸\n2. c", "- «xy»z"] {
        let state = state_of(before);
        let rich = state.update(paste(&state, "- a\n  - n\n\nb", false).unwrap()).state();
        let plain = state.update(paste(&state, "- a\n  - n\n\nb", true).unwrap()).state();
        assert_eq!(rich.doc().to_string(), plain.doc().to_string(), "{before:?}");
        let undone = crate::history::undo(&rich).expect("undoable").state();
        assert_eq!(marked(&undone), before);
    }
}

#[test]
fn a_long_pasted_list_becomes_siblings_in_one_pass() {
    // Linear in the paste: one parse and one pass over its spans, not a parse of the block per line.
    let list: String = (0..20_000).map(|n| format!("- item {n}\n  - nested {n}\n")).collect();
    let state = state_of("- ‸");
    let next = state.update(paste(&state, &list, false).unwrap()).state();
    let doc = next.doc().to_string();
    assert!(doc.starts_with("- item 0\n  - nested 0\n- item 1\n"));
    assert!(doc.ends_with("- item 19999\n  - nested 19999\n"));
    assert_eq!(doc.matches("\n- item").count(), 19_999);
}

#[test]
fn in_source_mode_a_cell_takes_a_paste_as_written() {
    let source = Config { mode: crate::decoration::ViewMode::Source, ..Config::default() };
    let state = EditorState::with_selection(Text::from_str("| a |\n|---|"), Selection::cursor(3), Arc::new(source));
    for spec in [paste(&state, "x|y\r\nz", false), drop_text(&state, "x|y\r\nz")] {
        assert_eq!(state.update(spec.unwrap()).state().doc().to_string(), "| ax|y\nz |\n|---|");
    }
    // Shown as a table, the cell escapes the pipe and folds the line break.
    run("| a‸ |\n|---|", |s| paste(s, "x|y\r\nz", false), "| ax\\|y z‸ |\n|---|");
}
