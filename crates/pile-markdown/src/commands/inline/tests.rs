//! Auto-pair, formatting, highlight, headings, links and URL paste (`e2/structure.md` §5-7, D16).

use super::*;
use crate::commands::tests::{marked, state_of};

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
    // Plain instead.
    none("see «docs» now", |s| paste(s, "https://x.y/a", true));
    none("see «docs» now", |s| paste(s, "not a url", false));
    none("see «https://old.z» now", url);
    none("«a\nb»", url);
    none("`co‸de`", url);
    none("[li‸nk](u)", url);
    none("```\nco‸de\n```", url);
    none("| a‸ |\n|---|", url);
    none("**a «b** c»", url);
}
