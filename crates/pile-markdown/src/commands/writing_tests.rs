//! Writing feel (W1–W10, `research/editor-core/writing-feel.md` §4): every row of its behaviour table typed key by
//! key through the commands and the state, as a writer types it. Each row checks what shows while the caret is
//! still on the line, what shows once Enter is pressed or the caret leaves, and the bytes. After every key the
//! syntax is the full parse of the same reading (I9 with I4′).
//!
//! A line of what shows is `kind text`: the line's kind (`P`, `H1`…, `ul`/`ol` with `+` on an item's later lines,
//! `code`, `rule`, `·` blank), `>` per quote level before it, the list depth after it when nested; then its text
//! as drawn, hidden syntax left out, a checkbox as `☐`/`☑`, text in the marker colour inside
//! `⟨⟩`. `(hidden)` is a line the parse hides (a setext underline).

use std::sync::Arc;

use super::layout::{Layout, Point, Rect, move_to_line_boundary, move_vertically};
use super::tests::{marked, state_of};
use super::*;
use crate::change::ChangeSet;
use crate::decoration::{InlineDeco, InlineDecorations, InlineStyle, InlineWidget, LineKind, line_infos, parse_hidden};
use crate::reveal::{Reveal, RevealInput};
use crate::state::{Config, EnterMode};
use crate::transaction::{Origin, Select};

/// No layout: vertical motion goes by hard lines.
struct Unlaid;

impl Layout for Unlaid {
    fn coords_at(&self, _: usize, _: Assoc) -> Option<Rect> {
        None
    }

    fn pos_at(&self, _: Point, _: Option<bool>) -> (usize, Assoc) {
        (0, Assoc::After)
    }

    fn scan_step(&self) -> f32 {
        10.0
    }

    fn content_bounds(&self) -> (f32, f32) {
        (0.0, 800.0)
    }

    fn doc_height(&self) -> f32 {
        0.0
    }
}

/// One 20 px row per shown line, 10 px a byte: the page as the editor lays it out, fence lines included (they show
/// while the caret is in the block).
struct Rows(Vec<(usize, usize, f32)>, usize);

impl Rows {
    fn of(state: &EditorState) -> Rows {
        let doc = state.doc();
        let rows = (0..doc.line_count())
            .map(|n| doc.line(n))
            .filter(|line| !hidden_line(state, line))
            .enumerate()
            .map(|(i, line)| (caret_floor(state, &line), line.to, i as f32 * 20.0))
            .collect();
        Rows(rows, doc.len())
    }
}

impl Layout for Rows {
    fn coords_at(&self, pos: usize, _: Assoc) -> Option<Rect> {
        let &(from, _, top) = self.0.iter().find(|r| r.0 <= pos && pos <= r.1)?;
        let x = (pos - from) as f32 * 10.0;
        Some(Rect { left: x, top, right: x, bottom: top + 20.0 })
    }

    fn pos_at(&self, p: Point, _: Option<bool>) -> (usize, Assoc) {
        if p.y >= self.doc_height() {
            return (self.1, Assoc::Before);
        }
        let Some(&(from, to, _)) = self.0.iter().find(|r| r.2 <= p.y && p.y < r.2 + 20.0) else { return (0, Assoc::After) };
        (from + ((p.x / 10.0).round().max(0.0) as usize).min(to - from), Assoc::After)
    }

    fn scan_step(&self) -> f32 {
        10.0
    }

    fn content_bounds(&self) -> (f32, f32) {
        (0.0, 800.0)
    }

    fn doc_height(&self) -> f32 {
        self.0.len() as f32 * 20.0
    }
}

/// A page from a marked document (`‸` the caret), Enter as `enter` says.
fn page(enter: EnterMode, marked: &str) -> EditorState {
    let state = state_of(marked);
    let config = Config { enter, multiple_selections: false, ..(**state.config()).clone() };
    state.reconfigure(Arc::new(config))
}

/// The syntax is exactly the full parse of the document with the state's provisional line read as typed (I9, I4′).
#[track_caller]
fn assert_exact(state: &EditorState) {
    assert_eq!(crate::syntax_shape(state.syntax()), crate::syntax_shape(&crate::full_parse(state)), "{:?}", state.doc().to_string());
}

fn run(state: &EditorState, spec: Option<TransactionSpec>) -> EditorState {
    let next = spec.map_or_else(|| state.clone(), |spec| state.update(spec).state());
    assert_exact(&next);
    next
}

/// Types one character as the editor does: a pairing rule, else the character as typed.
fn type_char(state: &EditorState, c: char) -> EditorState {
    let text = c.to_string();
    let spec = inline::type_text(state, &text, inline::AutoPair::default())
        .unwrap_or_else(|| state.replace_selection(&text).with_user_event(UserEvent::Input(Input::Type)));
    run(state, Some(spec))
}

/// Presses `keys`: characters are typed; `⏎` Enter, `⇧⏎` a soft break, `⌫` Backspace, `⌦` Delete, `⇥` Tab, `⇧⇥`
/// Shift-Tab, `↑`/`↓` a row (`layout` laid out), `←`/`→` a character, `⇧←`/`⇧→` a character selected, `⌥←` a
/// word, `⌘←` the line's start.
fn keys_in(state: &EditorState, keys: &str, laid_out: bool) -> EditorState {
    let mut state = state.clone();
    let mut chars = keys.chars().peekable();
    while let Some(c) = chars.next() {
        let modifier = matches!(c, '⇧' | '⌘' | '⌥').then(|| chars.next().expect("a key after a modifier"));
        let layout: Box<dyn Layout> = if laid_out { Box::new(Rows::of(&state)) } else { Box::new(Unlaid) };
        state = match (c, modifier) {
            ('⏎', None) => run(&state, structure::enter(&state)),
            ('⇧', Some('⏎')) => run(&state, structure::soft_break(&state)),
            ('⌫', None) => run(&state, inline::backspace_pair(&state, inline::AutoPair::default()).or_else(|| structure::backspace(&state))),
            ('⌦', None) => run(&state, delete_char_forward(&state)),
            ('⇥', None) => run(&state, structure::indent(&state)),
            ('⇧', Some('⇥')) => run(&state, structure::outdent(&state)),
            ('↑', None) => run(&state, move_vertically(&state, &*layout, false, None)),
            ('↓', None) => run(&state, move_vertically(&state, &*layout, true, None)),
            ('←', None) => run(&state, move_char_backward(&state)),
            ('→', None) => run(&state, move_char_forward(&state)),
            ('⇧', Some('←')) => run(&state, select_char_backward(&state)),
            ('⇧', Some('→')) => run(&state, select_char_forward(&state)),
            ('⌥', Some('←')) => run(&state, move_word_backward(&state)),
            ('⌘', Some('←')) => run(&state, move_to_line_boundary(&state, &*layout, false)),
            (c, None) => type_char(&state, c),
            (c, Some(m)) => panic!("no key {c}{m}"),
        };
    }
    state
}

fn keys(state: &EditorState, keys: &str) -> EditorState {
    keys_in(state, keys, false)
}

/// The caret leaves the line by a click: to the document's start, or from its first line to its end.
fn leave(state: &EditorState) -> EditorState {
    let doc = state.doc();
    let to = if doc.line_at(state.selection().main().head()).number == 0 { doc.len() } else { 0 };
    run(state, Some(TransactionSpec::select(Selection::cursor(to)).with_user_event(UserEvent::Select(Select::Pointer))))
}

/// What the page shows, a line each (see the module's doc).
fn show(state: &EditorState) -> Vec<String> {
    let doc = state.doc();
    let none = ChangeSet::empty(doc.len());
    let reveal = Reveal::compute(doc, state.syntax(), state.selection(), RevealInput { freeze: None }, &Reveal::default(), none.desc());
    let mut out = Vec::new();
    for (start, block) in state.syntax().blocks() {
        let text = doc.slice_to_string(start..start + block.len());
        let inline = InlineDecorations::for_block(doc, start, block, &reveal);
        let entries = inline.set().entries();
        for info in line_infos(doc, start, block, &text, 0) {
            if parse_hidden(block, &info) {
                out.push("(hidden)".to_string());
                continue;
            }
            let style = info.style;
            let kind = match style.kind {
                LineKind::Paragraph => "P".to_string(),
                LineKind::Heading(level) => format!("H{level}"),
                LineKind::Item { ordered, first, .. } => format!("{}{}", if ordered { "ol" } else { "ul" }, if first { "" } else { "+" }),
                LineKind::Code { .. } => "code".to_string(),
                LineKind::Html => "html".to_string(),
                LineKind::Table => "table".to_string(),
                LineKind::Rule => "rule".to_string(),
                LineKind::Frontmatter => "fm".to_string(),
                LineKind::Definitions => "defs".to_string(),
                LineKind::Blank => "·".to_string(),
            };
            let depth = if style.list_depth > 1 { style.list_depth.to_string() } else { String::new() };
            let mut drawn = String::new();
            let mut in_marker = false;
            let mut at = info.start;
            while at < info.end {
                let c = text[at..].chars().next().expect("a char");
                let widget = entries.iter().find(|e| e.from == at && e.to > at && matches!(e.value, InlineDeco::Replace(Some(_))));
                let hidden = entries.iter().any(|e| e.from <= at && at < e.to && e.value == InlineDeco::Replace(None));
                let marker = entries.iter().any(|e| e.from <= at && at < e.to && e.value == InlineDeco::Mark(InlineStyle::Marker));
                if let Some(widget) = widget {
                    drawn.push_str(match widget.value {
                        InlineDeco::Replace(Some(InlineWidget::Checkbox { checked: true })) => "☑",
                        InlineDeco::Replace(Some(InlineWidget::Checkbox { checked: false })) => "☐",
                        _ => "▢",
                    });
                    at = widget.to;
                    continue;
                }
                if !hidden {
                    if marker != in_marker {
                        drawn.push(if marker { '⟨' } else { '⟩' });
                        in_marker = marker;
                    }
                    drawn.push(c);
                }
                at += c.len_utf8();
            }
            if in_marker {
                drawn.push('⟩');
            }
            let line = format!("{}{kind}{depth} {drawn}", ">".repeat(style.quote_depth as usize));
            out.push(line.trim_end().to_string());
        }
    }
    out
}

/// The document without its caret mark.
fn bytes(state: &EditorState) -> String {
    state.doc().to_string()
}

/// Types `typed` at the caret of `doc` (Line Enter, as the table was measured) and checks what shows, then what
/// shows after the caret leaves the line, and the bytes.
#[track_caller]
fn row(doc: &str, typed: &str, shows: &[&str], left: &[&str]) {
    let typing = keys(&page(EnterMode::Line, doc), typed);
    assert_eq!(show(&typing), shows, "{doc:?} + {typed:?} while typing ({:?})", marked(&typing));
    let doc_bytes = bytes(&typing);
    let gone = leave(&typing);
    assert_eq!(show(&gone), left, "{doc:?} + {typed:?} after leaving");
    assert_eq!(bytes(&gone), doc_bytes, "leaving changes no byte");
}

/// Types `typed` (Line Enter) and checks the bytes and caret.
#[track_caller]
fn typed(doc: &str, typed: &str, expected: &str) {
    typed_in(EnterMode::Line, doc, typed, expected);
}

#[track_caller]
fn typed_in(mode: EnterMode, doc: &str, typed: &str, expected: &str) {
    let state = keys(&page(mode, doc), typed);
    assert_eq!(marked(&state), expected, "{doc:?} + {typed:?} ({mode:?})");
}

const PAGE: &str = "‸\n\nend";

// --- W2: a bare marker is text. ---

#[test]
fn a_bare_marker_shows_as_typed_in_the_marker_colour() {
    for marker in ["#", "##", "######", "-", "*", "+", ">", "1.", "1)", "2024."] {
        let text = format!("P ⟨{marker}⟩");
        row(PAGE, marker, &[&text, "·", "P end"], &[&text, "·", "P end"]);
    }
    // Not a marker: text, in the text colour.
    row(PAGE, "#######", &["P #######", "·", "P end"], &["P #######", "·", "P end"]);
    row(PAGE, "#T", &["P #T", "·", "P end"], &["P #T", "·", "P end"]);
    row(PAGE, "1", &["P 1", "·", "P end"], &["P 1", "·", "P end"]);
}

#[test]
fn a_bare_marker_is_text_on_every_line() {
    let shown = |doc: &str| show(&page(EnterMode::Line, doc));
    // Under a paragraph it continues it; under an item, the item's text; a quote's own `>` lines stay the quote's.
    assert_eq!(shown("text\n#\nmore‸"), ["P text", "P ⟨#⟩", "P more"]);
    assert_eq!(shown("- a\n-\n\n‸x"), ["ul a", "ul+ ⟨-⟩", "·", "P x"]);
    assert_eq!(shown("> a\n>\n> b\n\n‸x"), [">P a", ">P", ">P b", "·", "P x"]);
    assert_eq!(shown("> -\n\n‸x"), [">P ⟨-⟩", "·", "P x"]);
    // A table ends at one as at any block, and the line is text.
    assert_eq!(shown("| a |\n|---|\n| b |\n-\n\n‸x")[3], "P ⟨-⟩");
    // `-` under text is no setext underline (W11): it continues the paragraph too, away from the caret as well.
    assert_eq!(shown("something\n-\n\n‸x"), ["P something", "P ⟨-⟩", "·", "P x"]);
    // Two dashes are one, read as the bytes say away from the caret (W5 holds it while typed).
    assert_eq!(shown("something\n--\n\n‸x"), ["H2 something", "(hidden)", "·", "P x"]);
}

// --- W3: a space commits a block marker. ---

#[test]
fn a_space_commits_a_marker_at_once() {
    row(PAGE, "# ", &["H1 ⟨# ⟩", "·", "P end"], &["H1", "·", "P end"]);
    row(PAGE, "## ", &["H2 ⟨## ⟩", "·", "P end"], &["H2", "·", "P end"]);
    row(PAGE, "# T", &["H1 ⟨# ⟩T", "·", "P end"], &["H1 T", "·", "P end"]);
    for bullet in ["- ", "* ", "+ "] {
        row(PAGE, bullet, &["ul", "·", "P end"], &["ul", "·", "P end"]);
    }
    row(PAGE, "- x", &["ul x", "·", "P end"], &["ul x", "·", "P end"]);
    row(PAGE, "1. ", &["ol", "·", "P end"], &["ol", "·", "P end"]);
    row(PAGE, "1) ", &["ol", "·", "P end"], &["ol", "·", "P end"]);
    row(PAGE, "1. x", &["ol x", "·", "P end"], &["ol x", "·", "P end"]);
    row(PAGE, "> ", &[">P", "·", "P end"], &[">P", "·", "P end"]);
    row(PAGE, "> x", &[">P x", "·", "P end"], &[">P x", "·", "P end"]);
}

#[test]
fn a_task_box_comes_with_the_space_after_it() {
    // `[` pairs.
    typed(PAGE, "- [", "- [‸]\n\nend");
    row(PAGE, "- [", &["ul []", "·", "P end"], &["ul []", "·", "P end"]);
    typed(PAGE, "- [ ]", "- [ ]‸\n\nend");
    // A box needs the space after it while typed (W3); followed by a line break, the bytes are a box once left.
    row(PAGE, "- [ ]", &["ul [ ]", "·", "P end"], &["ul ☐", "·", "P end"]);
    row("‸", "- [ ]", &["ul [ ]"], &["ul [ ]"]);
    row(PAGE, "- [ ] ", &["ul ☐", "·", "P end"], &["ul ☐", "·", "P end"]);
    row(PAGE, "- [ ] x", &["ul ☐x", "·", "P end"], &["ul ☐x", "·", "P end"]);
    row(PAGE, "- [x] ", &["ul ☑", "·", "P end"], &["ul ☑", "·", "P end"]);
    row(PAGE, "- [x] x", &["ul ☑x", "·", "P end"], &["ul ☑x", "·", "P end"]);
    // Not a task without its bullet.
    row(PAGE, "[ ] ", &["P [ ]", "·", "P end"], &["P [ ]", "·", "P end"]);
    row(PAGE, "[ ] x", &["P [ ] x", "·", "P end"], &["P [ ] x", "·", "P end"]);
}

#[test]
fn inline_markup_and_lone_delimiters_stay_text() {
    for text in ["`", "``", "--", "**", "_", "__", "~~", "==", "|", "| a | b |"] {
        let line = format!("P {text}");
        row(PAGE, text, &[&line, "·", "P end"], &[&line, "·", "P end"]);
    }
    // Delimiters show while the caret is in the span (D10), as before.
    row(PAGE, "a **b**", &["P a ⟨**⟩b⟨**⟩", "·", "P end"], &["P a b", "·", "P end"]);
}

// --- W10: a block marker shows as its source while the caret is in it. ---

/// What shows of `doc` (`‸` the caret) after `typed`, and the document with its caret.
fn walk(doc: &str, typed: &str) -> (Vec<String>, String) {
    let state = keys(&page(EnterMode::Line, doc), typed);
    (show(&state), marked(&state))
}

#[test]
fn a_headings_marker_shows_in_the_line_while_the_caret_is_on_it() {
    let shown = |doc: &str| show(&page(EnterMode::Line, doc));
    assert_eq!(shown("## T‸"), ["H2 ⟨## ⟩T"]);
    assert_eq!(shown("‸###### T ##"), ["H6 ⟨###### ⟩T"], "the closing sequence stays hidden");
    assert_eq!(shown("> ## q‸"), [">H2 ⟨## ⟩q"], "the quote's `>` stays hidden");
    assert_eq!(shown("# T\n\nx‸"), ["H1 T", "·", "P x"], "only on the caret's line");
    assert_eq!(shown("T‸\n==="), ["H1 T", "(hidden)"], "a setext heading has no `#`s to show");
    assert_eq!(shown("#‸"), ["P ⟨#⟩"], "a bare `#` is text (W2)");
    // A selection shows the markers of the lines its ends are on.
    assert_eq!(shown("# «a\n\n# b»\n\n# c"), ["H1 ⟨# ⟩a", "·", "H1 ⟨# ⟩b", "·", "H1 c"]);
}

#[test]
fn left_from_an_items_text_walks_into_its_marker() {
    // Where the text starts the marker is drawn; ← steps into it, and every byte of it is a stop.
    assert_eq!(walk("a\n- [ ] ‸task", ""), (vec!["P a".into(), "ul ☐task".into()], "a\n- [ ] ‸task".into()));
    assert_eq!(walk("a\n- [ ] ‸task", "←"), (vec!["P a".into(), "ul ⟨- [ ] ⟩task".into()], "a\n- [ ]‸ task".into()));
    let stops: Vec<String> = (1..=7).map(|n| walk("a\n- [ ] ‸task", &"←".repeat(n)).1).collect();
    assert_eq!(stops, ["a\n- [ ]‸ task", "a\n- [ ‸] task", "a\n- [‸ ] task", "a\n- ‸[ ] task", "a\n-‸ [ ] task", "a\n‸- [ ] task", "a‸\n- [ ] task"]);
    assert_eq!(walk("a\n- [ ] ‸task", "←←←←←←←").0, ["P a", "ul ☐task"], "off the line, drawn again");
    // → back out: the text's start draws it again.
    assert_eq!(walk("a\n- [ ] ‸task", "←→").0, ["P a", "ul ☐task"]);
    // Arriving from the line above lands where the text starts, the marker drawn.
    assert_eq!(walk("a‸\n- [ ] task", "→"), (vec!["P a".into(), "ul ☐task".into()], "a\n- [ ] ‸task".into()));
    // Numbers, quotes, nested items: the innermost marker only, its indentation and outer quotes still hidden.
    assert_eq!(walk("1. ‸one", "←"), (vec!["ol ⟨1. ⟩one".into()], "1.‸ one".into()));
    assert_eq!(walk("> ‸q", "←"), (vec![">P ⟨> ⟩q".into()], ">‸ q".into()));
    assert_eq!(walk("- a\n  - ‸b", "←←"), (vec!["ul a".into(), "ul2 ⟨- ⟩b".into()], "- a\n  ‸- b".into()));
    assert_eq!(walk("- a\n  - ‸b", "←←←").1, "- a‸\n  - b", "the indentation is no stop");
    assert_eq!(walk("> - ‸x", "←"), (vec![">ul ⟨- ⟩x".into()], "> -‸ x".into()));
    // A line with no marker of its own: ← goes on to the line above.
    assert_eq!(walk("- a\n  ‸b", "←").1, "- a‸\n  b");
    // ⌥← in a marker goes to its start; from the text's start, to the line above's last word.
    assert_eq!(walk("x\n- [ ] ‸task", "←←⌥←").1, "x\n‸- [ ] task");
    assert_eq!(walk("x\n- [ ] ‸task", "⌥←").1, "‸x\n- [ ] task");
}

#[test]
fn the_line_start_keys_land_on_the_text_not_in_the_marker() {
    // ⌘← (laid out or not) from inside the marker, and from the text.
    for laid in [false, true] {
        assert_eq!(marked(&keys_in(&page(EnterMode::Line, "- [ ] ta‸sk"), "⌘←", laid)), "- [ ] ‸task");
        assert_eq!(marked(&keys_in(&page(EnterMode::Line, "- [ ] ‸task"), "←←⌘←", laid)), "- [ ] ‸task");
        assert_eq!(marked(&keys_in(&page(EnterMode::Line, "## ‸T"), "←⌘←", laid)), "## ‸T");
    }
    let start = |doc: &str| marked(&run(&page(EnterMode::Line, doc), move_to_paragraph_start(&page(EnterMode::Line, doc))));
    assert_eq!(start("- [ ]‸ task"), "- [ ] ‸task", "⌃A");
}

#[test]
fn a_selection_shows_the_marker_its_end_is_in() {
    let (shown, _) = walk("- [ ] ‸task", "⇧←");
    assert_eq!(shown, ["ul ⟨- [ ] ⟩task"]);
    // Ending where the text starts, it leaves the marker drawn; covering a marker doesn't show it.
    assert_eq!(walk("- [ ] ‸task", "⇧→").0, ["ul ☐task"]);
    assert_eq!(show(&page(EnterMode::Line, "«a\n- [ ] b\nc»")), ["P a", "ul ☐b", "ul+ c"]);
}

#[test]
fn typing_in_a_marker_edits_its_source() {
    // The box ticked by typing: select the space inside it, type `x`.
    assert_eq!(walk("- [ ] ‸task", "←←⇧←x"), (vec!["ul ⟨- [x] ⟩task".into()], "- [x‸] task".into()));
    assert_eq!(walk("- [ ] ‸task", "←←⇧←x→→").0, ["ul ☑task"]);
    // Or the space deleted, then `x`: in between the line is a bullet whose text is `[]`.
    assert_eq!(walk("- [ ] ‸task", "←←⌫"), (vec!["ul [] task".into()], "- [‸] task".into()));
    assert_eq!(walk("- [ ] ‸task", "←←⌫x"), (vec!["ul ⟨- [x] ⟩task".into()], "- [x‸] task".into()));
    // A heading's level, one `#` at a time.
    assert_eq!(walk("## ‸Title", "←⌫"), (vec!["H1 ⟨# ⟩Title".into()], "#‸ Title".into()));
    assert_eq!(walk("## ‸Title", "←⌫#"), (vec!["H2 ⟨## ⟩Title".into()], "##‸ Title".into()));
    // A number retyped.
    assert_eq!(walk("1. one\n1. ‸two", "←←⌫2"), (vec!["ol one".into(), "ol ⟨2. ⟩two".into()], "1. one\n2‸. two".into()));
    // ⌦ in the marker takes the character after the caret.
    assert_eq!(walk("- [x] ‸done", "←←←⌦").1, "- [‸] done");
}

#[test]
fn structure_keys_in_a_marker_act_where_the_text_starts() {
    // The same bytes as the key where the text starts (a key that does nothing there does nothing here).
    let same = |doc: &str, into: &str, key: &str| {
        let inside = keys(&keys(&page(EnterMode::Line, doc), into), key);
        let at_text = keys(&page(EnterMode::Line, doc), key);
        assert_eq!(bytes(&inside), bytes(&at_text), "{doc:?}: {into}{key}");
    };
    for key in ["⏎", "⇧⏎", "⇥", "⇧⇥"] {
        same("- a\n- [ ] ‸b", "←←", key);
        same("- a\n  - ‸b", "←", key);
        same("1. a\n2. ‸b", "←←←", key);
        same("## ‸T", "←", key);
    }
    // ⌫ at the marker's start too (W7: the whole marker goes), and elsewhere in it one character.
    same("a\n\n- [ ] ‸b", "←←←←←←", "⌫");
    same("- a\n  - ‸b", "←←", "⌫");
    same("## ‸T", "←←←", "⌫");
    assert_eq!(marked(&keys(&page(EnterMode::Line, "- [ ] ‸b"), "←⌫")), "- [ ‸ b");
}

#[test]
fn the_page_keeps_a_caret_in_a_marker_and_moves_one_in_hidden_indentation() {
    let placed = |doc: &str| {
        let state = page(EnterMode::Line, doc);
        page_selection(&state, state.selection()).map(|s| s.main().head())
    };
    assert_eq!(placed("‸- [ ] a"), None);
    assert_eq!(placed("- [ ‸] a"), None);
    assert_eq!(placed("- a\n ‸ - b"), Some(8), "inside the indentation: to where the text starts");
    assert_eq!(placed(">‸ > q"), Some(4), "an outer quote's `>` is no stop");
    assert_eq!(placed("> ‸> q"), None, "the inner one is the line's marker");
}

// --- W5: lines that reshape other lines wait. ---

#[test]
fn a_fence_waits_for_enter_and_nothing_below_changes() {
    for fence in ["```", "```js", "~~~"] {
        let line = format!("P {fence}");
        let open = format!("code ⟨{fence}⟩");
        row(PAGE, fence, &[&line, "·", "P end"], &[&open, "code", "code end"]);
        // Enter: the block with its closing fence, the caret inside.
        let close = &fence[..3];
        typed(PAGE, &format!("{fence}⏎"), &format!("{fence}\n‸\n{close}\n\nend"));
    }
    // B7: between two lines already written.
    let state = keys(&page(EnterMode::Line, "Intro line.‸\n\nOutro line."), "⏎```");
    assert_eq!(show(&state), ["P Intro line.", "P ```", "·", "P Outro line."]);
    let state = keys(&state, "⏎x = 1");
    assert_eq!(bytes(&state), "Intro line.\n```\nx = 1\n```\n\nOutro line.");
    assert_eq!(show(&state)[4..], ["·", "P Outro line."]);
}

#[test]
fn a_rule_waits_for_enter() {
    for rule in ["---", "***", "___", "- - -"] {
        let line = format!("P {rule}");
        row(PAGE, rule, &[&line, "·", "P end"], &["rule", "·", "P end"]);
        typed(PAGE, &format!("{rule}⏎"), &format!("{rule}\n\n‸\n\nend"));
    }
    // A dash at a time: never a rule while typed.
    let mut state = page(EnterMode::Line, PAGE);
    for _ in 0..3 {
        state = keys(&state, "-");
        assert!(show(&state)[0].starts_with('P'), "{:?}", show(&state));
    }
}

#[test]
fn a_table_header_becomes_a_table_on_enter() {
    typed(PAGE, "| a | b |⏎", "| a | b |\n|---|---|\n| ‸  |   |\n\nend");
}

// --- Typed on the line right under a text line. ---

/// `something`, Enter (one line break), then `typed`.
#[track_caller]
fn under(typed: &str, shows: &[&str]) -> EditorState {
    let state = keys(&page(EnterMode::Line, "‸"), &format!("something⏎{typed}"));
    assert_eq!(show(&state), shows, "something⏎{typed}");
    state
}

#[test]
fn a_dash_under_text_never_flips_it_while_typed() {
    // B2: nothing ever flips; the bullet shows at the space.
    let mut state = keys(&page(EnterMode::Line, "‸"), "something⏎");
    for c in "- a thing".chars() {
        state = keys(&state, &c.to_string());
        assert_eq!(show(&state)[0], "P something", "after {c:?} in {:?}", bytes(&state));
    }
    under("-", &["P something", "P ⟨-⟩"]);
    under("- ", &["P something", "ul"]);
    under("- a", &["P something", "ul a"]);
    assert_eq!(bytes(&under("- a", &["P something", "ul a"])), "something\n- a");
    // Left with an arrow, the bytes say the same (W11, Sahil 2026-10-26): a lone `-` is no underline, so
    // `something` stays a paragraph and `- ` the empty item it showed as.
    let left = keys(&under("-", &["P something", "P ⟨-⟩"]), "↑");
    assert_eq!((show(&left), bytes(&left)), (vec!["P something".to_string(), "P ⟨-⟩".to_string()], "something\n-".to_string()));
    let left = keys(&under("- ", &["P something", "ul"]), "↑");
    assert_eq!((show(&left), bytes(&left)), (vec!["P something".to_string(), "ul".to_string()], "something\n- ".to_string()));
    assert_eq!(show(&keys(&left, "↓")), ["P something", "ul"]);
    // Enter on `-` is Enter on text; on `- ` Enter on an empty item, which ends the list with a blank line (W7).
    let entered = keys(&under("-", &["P something", "P ⟨-⟩"]), "⏎");
    assert_eq!(marked(&entered), "something\n-\n‸");
    assert_eq!(show(&entered)[..2], ["P something", "P ⟨-⟩"]);
    let entered = keys(&under("- ", &["P something", "ul"]), "⏎");
    assert_eq!((marked(&entered), show(&entered)[0].as_str()), ("something\n\n‸".to_string(), "P something"));
}

#[test]
fn dashes_under_text_become_a_rule_on_enter() {
    under("--", &["P something", "P --"]);
    under("---", &["P something", "P ---"]);
    let entered = keys(&under("---", &["P something", "P ---"]), "⏎");
    assert_eq!(marked(&entered), "something\n\n---\n\n‸");
    assert_eq!(show(&entered), ["P something", "·", "rule", "·"]);
    let left = keys(&under("---", &["P something", "P ---"]), "↑");
    assert_eq!(show(&left), ["H2 something", "(hidden)"]);
    // Typed the long way: Enter after `---` is a separator, Typora's S17 and Sahil's call (D10).
    typed("‸", "First part.⏎---⏎Second part.", "First part.\n\n---\n\nSecond part.‸");
}

#[test]
fn equals_under_text_stay_text() {
    under("=", &["P something", "P ="]);
    under("==", &["P something", "P =="]);
    under("===", &["P something", "P ==="]);
    let entered = keys(&under("===", &["P something", "P ==="]), "⏎");
    assert_eq!(marked(&entered), "something\n\n===\n‸");
    let left = keys(&under("===", &["P something", "P ==="]), "↑");
    assert_eq!(show(&left), ["H1 something", "(hidden)"]);
    // `==highlight==` can start here.
    under("==hi==", &["P something", "P ⟨==⟩hi⟨==⟩"]);
}

#[test]
fn other_markers_under_text() {
    under("*", &["P something", "P ⟨*⟩"]);
    under("* ", &["P something", "ul"]);
    under("* a", &["P something", "ul a"]);
    under("***", &["P something", "P ***"]);
    assert_eq!(show(&keys(&under("***", &["P something", "P ***"]), "↑")), ["P something", "rule"]);
    under("#", &["P something", "P ⟨#⟩"]);
    under("# ", &["P something", "H1 ⟨# ⟩"]);
    under("# a", &["P something", "H1 ⟨# ⟩a"]);
    under(">", &["P something", "P ⟨>⟩"]);
    under("> a", &["P something", ">P a"]);
    under("1.", &["P something", "P ⟨1.⟩"]);
    under("1. ", &["P something", "ol"]);
    under("1. a", &["P something", "ol a"]);
    // CommonMark keeps `2. a` as text under a paragraph.
    under("2. ", &["P something", "P 2."]);
    under("2. a", &["P something", "P 2. a"]);
    under("```", &["P something", "P ```"]);
    under("|", &["P something", "P |"]);
}

#[test]
fn tab_on_the_empty_bullet_under_an_item_keeps_the_item() {
    // B3.
    let state = keys(&page(EnterMode::Line, "‸"), "- fruit⏎⇥");
    assert_eq!((marked(&state), show(&state)), ("- fruit\n  - ‸".to_string(), vec!["ul fruit".to_string(), "ul2".to_string()]));
    let state = keys(&state, "apple");
    assert_eq!(show(&state), ["ul fruit", "ul2 apple"]);
    // Left empty: the bytes say the same (W11), the nested empty item under `fruit`.
    let left = keys(&keys(&page(EnterMode::Line, "‸"), "- fruit⏎⇥"), "↑");
    assert_eq!(show(&left), ["ul fruit", "ul2"]);
}

// --- W6–W7: Enter and Backspace. ---

#[test]
fn enter_on_a_bare_marker_is_enter_on_text() {
    for marker in ["#", "-", "1.", ">"] {
        typed(PAGE, &format!("{marker}⏎"), &format!("{marker}\n‸\n\nend"));
        typed_in(EnterMode::Paragraph, PAGE, &format!("{marker}⏎"), &format!("{marker}\n\n‸\n\nend"));
    }
}

#[test]
fn enter_after_a_heading_and_on_empty_items() {
    typed("‸", "# ⏎", "# \n‸");
    assert_eq!(show(&keys(&page(EnterMode::Line, "‸"), "# ⏎"))[0], "H1");
    typed("‸", "# T⏎", "# T\n‸");
    for empty in ["- ", "- [ ] ", "1. ", "> "] {
        typed("‸", &format!("{empty}⏎"), "‸");
    }
    typed("‸", "- x⏎", "- x\n- ‸");
    typed("‸", "- [ ] x⏎", "- [ ] x\n- [ ] ‸");
    typed("‸", "1. x⏎", "1. x\n2. ‸");
    typed("‸", "> x⏎", "> x\n> ‸");
}

#[test]
fn backspace_takes_one_character_after_a_bare_marker() {
    typed("‸", "#⌫", "‸");
    typed("‸", "-⌫", "‸");
    typed("‸", "1.⌫", "1‸");
    typed("‸", "---⌫", "--‸");
    typed("‸", "```⌫", "``‸");
}

#[test]
fn backspace_right_after_the_committing_space_takes_only_it() {
    for marker in ["#", "-", "1.", ">", "- [ ]", "* ", "1)"] {
        let marker = marker.trim_end();
        typed("‸", &format!("{marker} ⌫"), &format!("{marker}‸"));
    }
    // And the next one the marker's last character, as text (S43).
    typed("‸", "-⌫>⌫1.⌫⌫- ⌫⌫Plain text", "Plain text‸");
    // Not right after typing it: the whole marker (an item's text start, a heading's).
    typed("‸", "- a⌫⌫", "‸");
    typed("‸", "# a⌫⌫", "‸");
}

#[test]
fn backspace_at_an_items_text_start_takes_the_whole_marker() {
    typed("‸", "- [ ] x←⌫", "‸x");
    // D6: the box and the bullet together, a paragraph after the list.
    typed("‸", "- [ ] a⏎b⌘←⌫", "- [ ] a\n\n‸b");
    typed("‸", "- [ ] a⏎b⌘←⌫⌫", "- [ ] a‸b");
    // A nested item moves out one level, its box kept.
    typed("- [ ] a\n  - [ ] ‸b", "⌫", "- [ ] a\n- [ ] ‸b");
}

#[test]
fn checklists_typed_as_a_writer_does() {
    typed("‸", "- [ ] a⏎⏎", "- [ ] a\n\n‸");
    typed("‸", "- [ ] a⏎⌫", "- [ ] a\n\n‸");
    typed("‸", "- [ ] a⏎⇥", "- [ ] a\n  - [ ] ‸");
    typed("‸", "- [ ] a⏎⇥⏎", "- [ ] a\n- [ ] ‸");
    typed("‸", "- [ ] a⏎⇥⏎⏎", "- [ ] a\n\n‸");
    typed("‸", "- [ ] a⏎⇥⇧⇥", "- [ ] a\n- [ ] ‸");
    typed("‸", "- [ ] a⏎⇥⌫", "- [ ] a\n- [ ] ‸");
    typed("‸", "- [ ] a⏎⇥b⇧⇥", "- [ ] a\n- [ ] b‸");
    typed("‸", "- [ ] a⏎⇥b⏎", "- [ ] a\n  - [ ] b\n  - [ ] ‸");
    typed("‸", "- [x] done⏎", "- [x] done\n- [ ] ‸");
    typed("‸", "- a⏎⇥⏎", "- a\n- ‸");
    typed("‸", "- a⏎⇥⇧⇥", "- a\n- ‸");
    // Sessions 02, 23, 44.
    typed("‸", "- [ ] pack⏎⇥passport⏎⇧⇥tickets", "- [ ] pack\n  - [ ] passport\n- [ ] tickets‸");
    typed("- [ ] pack\n  - [ ] passport‸", "⏎⇧⇥tickets", "- [ ] pack\n  - [ ] passport\n- [ ] tickets‸");
    typed(
        "‸",
        "- [ ] buy milk⏎call mum⏎⇥find her new number⏎⇧⇥book flights⏎⏎That's it for today.",
        "- [ ] buy milk\n- [ ] call mum\n  - [ ] find her new number\n- [ ] book flights\n\nThat's it for today.‸",
    );
    // D8: Enter on an empty nested task, out one level (session 40).
    typed("- [ ] pack\n  - [ ] passport‸", "⏎⏎tickets", "- [ ] pack\n  - [ ] passport\n- [ ] tickets‸");
}

#[test]
fn leaving_a_quote_writes_the_blank_line() {
    // B5, session 06.
    typed(
        "‸",
        "> The best way out is always through.⏎— Robert Frost⏎⏎I keep coming back to this.",
        "> The best way out is always through.\n> — Robert Frost\n\nI keep coming back to this.‸",
    );
    typed("‸", "> q⏎⏎after", "> q\n\nafter‸");
    let state = keys(&page(EnterMode::Line, "‸"), "> q⏎⏎after");
    assert_eq!(show(&state), [">P q", "·", "P after"]);
    typed_in(EnterMode::Paragraph, "‸", "> q⏎⏎after", "> q\n\nafter‸");
    // Out of a nested quote, the outer one keeps a line of its own between.
    typed("‸", "> > q⏎⏎after", "> > q\n>\n> after‸");
}

// --- W8: Tab and Shift-Tab. ---

#[test]
fn tab_nests_items_and_types_a_tab_in_text() {
    for (doc, key) in [("#", "⇥"), ("# ", "⇥"), ("# T", "⇥"), (">", "⇥"), ("---", "⇥"), ("```", "⇥"), ("| a | b |", "⇥"), ("-", "⇥"), ("1.", "⇥")] {
        typed("‸", &format!("{doc}{key}"), &format!("{doc}\t‸"));
    }
    // The list's first item: nothing to nest under, nothing happens.
    for first in ["- ", "- x", "- [ ] ", "1. x"] {
        typed("‸", &format!("{first}⇥"), &format!("{first}‸"));
    }
    // At the top level Shift-Tab does nothing.
    for line in ["- x", "- [ ] x", "1. x", "x", "# x"] {
        typed("‸", &format!("{line}⇧⇥"), &format!("{line}‸"));
    }
    // B4: the empty task Enter made nests and comes back out.
    typed("‸", "- [ ] pack⏎⇥", "- [ ] pack\n  - [ ] ‸");
    typed("- [ ] pack\n  - [ ] passport\n  - [ ] ‸", "⇧⇥", "- [ ] pack\n  - [ ] passport\n- [ ] ‸");
}

// --- W9: ↓ out of a code block. ---

#[test]
fn down_from_a_code_blocks_last_line_leaves_it() {
    for laid_out in [false, true] {
        // B6, session 09.
        let state = keys_in(&page(EnterMode::Line, "‸"), "Run this:⏎```⏎let x = 1;⏎let y = 2;↓Done.", laid_out);
        assert_eq!(bytes(&state), "Run this:\n```\nlet x = 1;\nlet y = 2;\n```\nDone.", "laid out: {laid_out}");
        // ↑ from below lands on the last code line, not on the fence.
        let up = keys_in(&state, "↑", laid_out);
        assert_eq!(up.doc().line_at(up.selection().main().head()).number, 3, "laid out: {laid_out}");
        // ↓ inside the block still goes line by line.
        let inside = keys_in(&page(EnterMode::Line, "```\na‸\nb\n```\n"), "↓", laid_out);
        assert_eq!(inside.doc().line_at(inside.selection().main().head()).number, 2);
    }
    // No line after the block: the caret stays on the fence's line, the document's end.
    let last = keys(&page(EnterMode::Line, "```\na‸\n```"), "↓");
    assert_eq!(last.selection().main().head(), last.doc().len());
}

// --- D7, D11. ---

#[test]
fn tables_and_years() {
    let state = keys(&page(EnterMode::Line, "‸"), "| a | b |⏎1⇥2⏎z");
    let shown = show(&state);
    assert_eq!(shown.last().map(String::as_str), Some("P z"), "{shown:?}");
    assert_eq!(show(&keys(&page(EnterMode::Line, PAGE), "2024. x"))[0], "ol x");
}

// --- Paragraph Enter (pile's page). ---

#[test]
fn paragraph_enter_keeps_markers_apart_from_the_line_above() {
    let state = keys(&page(EnterMode::Paragraph, "‸"), "something⏎-");
    assert_eq!((bytes(&state), show(&state)), ("something\n\n-".to_string(), vec!["P something".to_string(), "·".to_string(), "P ⟨-⟩".to_string()]));
    typed_in(EnterMode::Paragraph, "‸", "something⏎- a", "something\n\n- a‸");
    typed_in(EnterMode::Paragraph, "‸", "First part.⏎---⏎Second part.", "First part.\n\n---\n\nSecond part.‸");
    typed_in(EnterMode::Paragraph, "‸", "Run this:⏎```⏎let x = 1;↓Done.", "Run this:\n\n```\nlet x = 1;\n```\nDone.‸");
    // A soft break still reaches the line under text: the same rules as Line Enter.
    let state = keys(&page(EnterMode::Paragraph, "‸"), "something⇧⏎- ");
    assert_eq!(show(&state), ["P something", "ul"]);
    typed_in(EnterMode::Paragraph, "‸", "something⇧⏎---⏎", "something\n\n---\n\n‸");
}

// --- W1 and I4′: the line being typed. ---

#[test]
fn the_line_being_typed_is_provisional_until_left() {
    let state = keys(&page(EnterMode::Line, "x\n\n‸"), "-");
    let provisional = state.provisional().expect("typing makes the line provisional");
    assert_eq!((provisional.line, provisional.since), (3, 1));
    // Moving along it keeps it; a character more keeps the version it started at.
    let along = keys(&state, "←-→");
    assert_eq!(along.provisional().map(|p| (p.line, p.since)), Some((3, 1)));
    // Leaving it, Enter, undo and an outside change end it.
    assert_eq!(keys(&state, "↑").provisional(), None);
    assert_eq!(keys(&state, "⏎").provisional(), None);
    let undone = crate::history::undo(&state).expect("an edit to undo").state();
    assert_exact(&undone);
    assert_eq!(undone.provisional(), None);
    let outside = run(&state, Some(TransactionSpec::edits([Edit::insert(0, "y")]).with_origin(Origin::external())));
    assert_eq!(outside.provisional(), None);
}

#[test]
fn moving_over_lines_never_changes_the_syntax() {
    // Navigation alone never reads a line again: the same syntax, so the same heights (I4′).
    let state = page(EnterMode::Line, "‸# Title\nsomething\n---\n\n- a\n  - \n\n```\ncode\n```\n> q\n>\n1. x\n");
    let mut at = state.clone();
    for key in ["↓"; 14].into_iter().chain(["↑"; 14]) {
        let next = keys(&at, key);
        assert!(Arc::ptr_eq(next.syntax(), at.syntax()), "{key} from {:?}", marked(&at));
        at = next;
    }
}

#[test]
fn leaving_the_line_commits_it_in_one_step() {
    let typing = keys(&page(EnterMode::Line, "‸"), "something⏎---");
    assert_eq!(typing.syntax().provisional(), Some(10));
    let left = keys(&typing, "↑");
    assert!(!Arc::ptr_eq(left.syntax(), typing.syntax()));
    let reparse = left.syntax().last_reparse().expect("the commit reports what it read");
    assert!(!reparse.full && reparse.window.contains(&10), "{reparse:?}");
    assert_eq!(left.syntax().provisional(), None);
    // A line whose reading didn't change commits with nothing to read.
    let plain = keys(&page(EnterMode::Line, "x\n\n‸"), "plain words");
    assert_eq!(plain.syntax().provisional(), None);
    assert!(Arc::ptr_eq(keys(&plain, "↑").syntax(), plain.syntax()));
}

#[test]
fn enter_reads_the_line_as_its_bytes_say() {
    // The committed reading Enter goes by, from the state's own.
    let typing = keys(&page(EnterMode::Line, "‸"), "something⏎---");
    let committed = typing.committed();
    assert_eq!((committed.provisional(), show(&committed)), (None, vec!["H2 something".to_string(), "(hidden)".to_string()]));
    assert_eq!(bytes(&committed), bytes(&typing));
}

#[test]
fn inline_openers_pair_as_before() {
    typed(PAGE, "a [", "a [‸]\n\nend");
    typed(PAGE, "a (", "a (‸)\n\nend");
    typed(PAGE, "a [l](u)", "a [l](u)‸\n\nend");
    row(PAGE, "a *i*", &["P a ⟨*⟩i⟨*⟩", "·", "P end"], &["P a i", "·", "P end"]);
    row(PAGE, "a `c`", &["P a ⟨`⟩c⟨`⟩", "·", "P end"], &["P a c", "·", "P end"]);
}

// --- Any keys a writer presses: the syntax stays the full parse of its reading, and moving never re-reads. ---

const KEYS: &[&str] = &["-", " ", "#", "`", "=", ">", "1", ".", "[", "]", "x", "*", "⏎", "⇧⏎", "⌫", "⇥", "⇧⇥", "↑", "↓", "←", "→"];
const STARTS: &[&str] = &["‸", "something\n‸", "- fruit\n- ‸", "> q‸", "```\ncode‸\n```\nafter", "‸\n\nIntro\n\n- a\n  - b\n\nOutro", "a\n\n‸---\n\nb"];

proptest::proptest! {
    #![proptest_config(crate::proptest_config(300))]

    #[test]
    fn any_keys_keep_the_reading_exact_and_moving_reads_nothing(
        start in 0..STARTS.len(),
        line_enter: bool,
        presses in proptest::collection::vec(0..KEYS.len(), 1..40),
    ) {
        let mode = if line_enter { EnterMode::Line } else { EnterMode::Paragraph };
        let mut state = page(mode, STARTS[start]);
        for press in presses {
            let key = KEYS[press];
            // `keys` checks the reading after every key (I9 with I4′).
            let next = keys(&state, key);
            if matches!(key, "↑" | "↓" | "←" | "→") && state.syntax().provisional().is_none() {
                proptest::prop_assert!(Arc::ptr_eq(next.syntax(), state.syntax()), "{key} re-read {:?}", marked(&state));
            }
            if let Some(provisional) = next.provisional() {
                proptest::prop_assert_eq!(next.doc().line_at(next.selection().main().head()).from, provisional.line);
            }
            state = next;
        }
    }
}

#[test]
fn enter_converts_held_markup_and_keeps_shown_items() {
    // Held as text while typed, converted by Enter, inside an item too.
    typed(PAGE, "- ```⏎", "- ```\n  ‸\n  ```\n\nend");
    typed(PAGE, "> ---⏎", "> ---\n\n> ‸\n\nend");
    // Shown as an item, Enter goes by what shows: a box waiting for its space is the item's text.
    typed(PAGE, "- [ ]⏎", "- [ ]\n- ‸\n\nend");
    // An empty item ends the list with a blank line, under text too.
    typed("something\n‸", "- ⏎", "something\n\n‸");
}

#[test]
fn every_enter_ends_the_line_being_typed() {
    // Leaving an empty item or quote is Enter too, whatever the transaction does (review, 2026-10-25).
    for (doc, typed) in [("‸", "- ⏎"), ("‸", "> ⏎"), ("‸", "- [ ] ⏎"), ("something\n‸", "- ⏎"), ("- a\n  - ‸", "x⌫⏎"), ("| a | b |\n|---|---|\n| ‸ |   |", "1⏎")] {
        let before = keys(&page(EnterMode::Line, doc), &typed[..typed.len() - '⏎'.len_utf8()]);
        assert!(before.provisional().is_some(), "{doc:?} + {typed:?}: typed on the line");
        let spec = structure::enter(&before).expect("Enter does something");
        assert_eq!(spec.origin.user_event, Some(UserEvent::Structure("enter")), "{doc:?} + {typed:?}");
        assert_eq!(run(&before, Some(spec)).provisional(), None, "{doc:?} + {typed:?}");
    }
}

#[test]
fn a_background_parse_landing_keeps_the_committing_space() {
    // W7 above the synchronous parse limit: the space typed after `-`, then a parse landing, then ⌫ (review,
    // 2026-10-25).
    let doc: String = (0..400).map(|i| format!("para {i}\n\n")).collect();
    let config = Arc::new(Config { sync_parse_limit: 2000, ..Config::default() });
    let state = EditorState::with_selection(Text::from_str(&doc), Selection::cursor(doc.len()), config);
    let typed = ["-", " "].iter().fold(state, |s, k| keys(&s, k));
    let space = typed.provisional().and_then(|p| p.space);
    assert_eq!(space, Some(doc.len() + 2));
    let parsed = Arc::new(crate::syntax::Syntax::parse_provisional(typed.doc(), typed.provisional().map(|p| p.line)));
    let effect = crate::transaction::Effect::SyntaxParsed { doc: typed.doc().clone(), syntax: parsed };
    let landed = run(&typed, Some(TransactionSpec::effects([effect])));
    assert!(!landed.syntax().is_stale());
    assert_eq!(landed.provisional(), typed.provisional(), "a parse landing changes neither text nor selection");
    let back = keys(&landed, "⌫");
    assert_eq!(&bytes(&back)[doc.len()..], "-");
}
