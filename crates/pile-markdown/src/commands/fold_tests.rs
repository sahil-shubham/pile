//! D26: the host's own frontmatter, folded and protected (`research/editor-core/e5/fold-source.md` §1.5, with
//! Obsidian's recorded bugs as cases). `‸` is a caret, `«…»` a selection (anchor at `«`).

use std::sync::Arc;

use proptest::prelude::*;

use super::layout::{Layout, Point, Rect, delete_to_line_boundary, move_to_line_boundary, move_vertically, row_step, select_vertically};
use super::tests::{marked, state_of};
use super::*;
use crate::history::undo;
use crate::state::Config;
use crate::transaction::Origin;

/// A pile page's frontmatter: a ULID `id` and `created`, then the one empty line pile writes.
const FM: &str = "---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24\n---\n\n";
/// The end of its last property line.
const LAST_PROPERTY: usize = 54;

/// pile's rule (`fold-source.md` §1.1): only `id`, a ULID, and `created`.
fn pile_own(front: &str) -> bool {
    let mut has_id = false;
    for line in front.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(id) = line.strip_prefix("id:") {
            let id = id.trim();
            has_id = id.len() == 26 && id.chars().all(|c| c.is_ascii_alphanumeric());
            if !has_id {
                return false;
            }
        } else if !line.starts_with("created:") {
            return false;
        }
    }
    has_id
}

/// [`state_of`] with pile's own-frontmatter test configured.
fn page(marked: &str) -> EditorState {
    let state = state_of(marked);
    let config = Config { own_frontmatter: Some(Arc::new(pile_own)), ..(**state.config()).clone() };
    state.reconfigure(Arc::new(config))
}

fn run(state: &EditorState, spec: TransactionSpec) -> EditorState {
    state.update(spec).state()
}

/// A monospace grid of the page as the editor shows it: 20 px rows, 10 px columns, `wrap` bytes a row, and no
/// rows for a folded frontmatter's lines.
struct PageGrid {
    rows: Vec<(usize, usize, f32)>,
    height: f32,
    end: usize,
    wrap: usize,
}

impl PageGrid {
    fn new(state: &EditorState, wrap: usize) -> PageGrid {
        let doc = state.doc();
        let skip = state.fold().map_or(0, |fold| fold.end);
        let mut rows = Vec::new();
        let mut y = 0.0;
        for n in 0..doc.line_count() {
            let line = doc.line(n);
            if line.from < skip || hidden_line(state, &line) {
                continue;
            }
            let mut from = caret_floor(state, &line);
            loop {
                let to = (from + wrap).min(line.to);
                rows.push((from, to, y));
                y += 20.0;
                if to == line.to {
                    break;
                }
                from = to;
            }
        }
        PageGrid { rows, height: y, end: doc.len(), wrap }
    }
}

impl Layout for PageGrid {
    fn coords_at(&self, pos: usize, assoc: Assoc) -> Option<Rect> {
        let mut rows = self.rows.iter().filter(|r| r.0 <= pos && pos <= r.1);
        let first = rows.next()?;
        let &(from, _, top) = match (assoc, rows.next()) {
            (Assoc::After, Some(next)) => next,
            _ => first,
        };
        let x = (pos - from) as f32 * 10.0;
        Some(Rect { left: x, top, right: x, bottom: top + 20.0 })
    }

    fn pos_at(&self, p: Point, _scan: Option<bool>) -> (usize, Assoc) {
        if p.y < 0.0 {
            return (self.rows[0].0, Assoc::After);
        }
        if p.y >= self.height {
            return (self.end, Assoc::Before);
        }
        let &(from, to, _) = self.rows.iter().find(|r| r.2 <= p.y && p.y < r.2 + 20.0).expect("rows tile the page");
        let column = ((p.x / 10.0).round().max(0.0) as usize).min(to - from);
        (from + column, if column == 0 { Assoc::After } else { Assoc::Before })
    }

    fn scan_step(&self) -> f32 {
        10.0
    }

    fn content_bounds(&self) -> (f32, f32) {
        (0.0, self.wrap as f32 * 10.0)
    }

    fn doc_height(&self) -> f32 {
        self.height
    }
}

/// No block laid out yet: vertical motion falls back to hard lines.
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

fn up(state: &EditorState) -> Option<TransactionSpec> {
    move_vertically(state, &PageGrid::new(state, 80), false, None)
}

fn down(state: &EditorState) -> Option<TransactionSpec> {
    move_vertically(state, &PageGrid::new(state, 80), true, None)
}

fn with_fm(body: &str) -> String {
    format!("{FM}{body}")
}

#[test]
fn own_frontmatter_folds_and_others_show() {
    let p = FM.len();
    assert_eq!(page(&with_fm("‸body")).fold(), Some(0..p));
    let tagged = "---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24\ntags: [a]\n---\n\n‸body";
    assert_eq!((page(tagged).fold(), page(tagged).own_frontmatter()), (None, None), "an Obsidian property shows the block");
    assert_eq!(page(tagged).page_start(), tagged.find("body").unwrap() - "‸".len());
    let dendron = "---\nid: abc\ncreated: 1600000000\n---\n\n‸body";
    assert_eq!(page(dendron).fold(), None, "Dendron's id is no ULID");
    assert_eq!(state_of(&with_fm("‸body")).fold(), None, "without the host's test every frontmatter shows");
    assert_eq!(state_of(&with_fm("‸body")).page_start(), p);
    assert_eq!(page("‸plain").fold(), None);
    assert_eq!(page("‸plain").page_start(), 0);
}

#[test]
fn the_fold_is_open_exactly_while_a_selection_end_is_inside() {
    let p = FM.len();
    let doc = with_fm("body");
    let at = |ranges: Vec<SelRange>| run(&page(&doc), TransactionSpec::select(Selection::new(ranges, 0)).with_user_event(UserEvent::Select(Select::Unfold)));
    assert!(at(vec![SelRange::cursor(p)]).fold().is_some());
    assert!(at(vec![SelRange::range(p, p + 2)]).fold().is_some());
    assert!(at(vec![SelRange::cursor(p - 1)]).fold().is_none());
    assert!(at(vec![SelRange::range(3, p + 2)]).fold().is_none());
    assert!(at(vec![SelRange::cursor(p + 1), SelRange::cursor(5)]).fold().is_none(), "one caret inside opens it");
}

#[test]
fn the_page_starts_after_the_closing_line_and_one_empty_line() {
    // pile's own split (`pile_core::page::front_len`): further blank lines are the page's.
    let p = FM.len();
    assert_eq!(page(&with_fm("\n\n‸body")).page_start(), p);
    assert_eq!(page("---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\n---\n‸body").page_start(), 39);
    assert_eq!(page(&format!("\u{feff}{FM}‸body")).page_start(), p + 3, "a byte order mark shifts it by its three bytes");
    assert_eq!(page(&with_fm("‸")).page_start(), p, "a page that is all frontmatter starts at its end");
    assert_eq!(page("---\r\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\r\n---\r\n\r\n‸b").page_start(), 44);
}

#[test]
fn nothing_steps_or_deletes_back_into_a_folded_frontmatter() {
    let state = page(&with_fm("‸body"));
    let commands: [(&str, Command); 10] = [
        ("←", move_char_backward),
        ("⇧←", select_char_backward),
        ("⌥←", move_word_backward),
        ("⌫", structure::backspace),
        ("plain ⌫", delete_char_backward),
        ("⌥⌫", delete_word_backward),
        ("⌘⌫ (pure part)", delete_to_paragraph_start),
        ("⌃⌫", delete_backward_by_decomposing),
        ("⌃T", transpose),
        ("⌘⇧↑", select_to_document_start),
    ];
    for (name, command) in commands {
        assert!(command(&state).is_none(), "{name} at the page start does nothing");
    }
    let grid = PageGrid::new(&state, 80);
    assert!(delete_to_line_boundary(&state, &grid, false).is_none(), "⌘⌫");
    let home = move_to_line_boundary(&state, &grid, false).map_or(state.clone(), |spec| run(&state, spec));
    assert_eq!(marked(&home), with_fm("‸body"), "⌘← stays at the page start");
    // ⇧↑ on the first row stops at the page's start.
    let state = page(&with_fm("bo‸dy"));
    let after = run(&state, select_vertically(&state, &PageGrid::new(&state, 80), false, None).unwrap());
    assert_eq!(marked(&after), with_fm("»bo«dy"));
    assert!(after.fold().is_some());
}

#[test]
fn the_host_and_the_input_method_cannot_reach_inside() {
    let p = FM.len();
    let state = page(&with_fm("‸body"));
    let selected = run(&state, TransactionSpec::select(Selection::range(0, 5)).with_user_event(UserEvent::Select(Select::Keyboard)));
    assert_eq!(marked(&selected), with_fm("‸body"), "set_selection(0..5) is clamped to the page");
    let pointer = run(&state, TransactionSpec::select(Selection::range(2, p + 2)).with_user_event(UserEvent::Select(Select::Pointer)));
    assert_eq!(marked(&pointer), with_fm("«bo»dy"), "a drag from above the page");
    for (from, to) in [(0, 3), (0, 0), (10, 20), (p - 1, p)] {
        let replaced = run(&state, TransactionSpec::edits([Edit::replace(from..to, "x")]).with_user_event(UserEvent::Input(Input::Type)));
        assert_eq!(replaced.doc().to_string(), with_fm("body"), "replace {from}..{to}");
    }
    let across = run(&state, TransactionSpec::edits([Edit::delete(p - 1..p + 2)]).with_user_event(UserEvent::Delete(Delete::Backward)));
    assert_eq!(across.doc().to_string(), with_fm("dy"), "a deletion across the page start loses only its part before it");
}

#[test]
fn a_host_filter_cannot_rewrite_a_transaction_into_the_folded_frontmatter() {
    // A transaction filter's replacement is resolved unfiltered: the fold's protection runs over it again.
    let rewrite = |event: UserEvent, remote: bool| -> crate::TransactionFilter {
        Arc::new(move |tr: &crate::Transaction| {
            (tr.user_event() == Some(UserEvent::Input(Input::Type))).then(|| {
                let origin = Origin { user_event: Some(event), remote, ..Origin::default() };
                vec![TransactionSpec::edits([Edit::replace(0..3, "+++")]).with_selection(Selection::cursor(1)).with_origin(origin)]
            })
        })
    };
    for (event, remote) in [
        (UserEvent::Input(Input::Type), false),
        (UserEvent::Select(Select::Unfold), false),
        (UserEvent::External, true),
    ] {
        let state = page(&with_fm("‸body"));
        let config = Config { transaction_filters: vec![rewrite(event, remote)], ..(**state.config()).clone() };
        let state = state.reconfigure(Arc::new(config));
        let typed = run(&state, state.replace_selection("x").with_user_event(UserEvent::Input(Input::Type)));
        assert_eq!(typed.doc().to_string(), with_fm("body"), "{event:?}: the frontmatter's bytes stay");
        if event != UserEvent::Select(Select::Unfold) {
            assert!(typed.fold().is_some(), "{event:?}: no selection end inside");
        }
    }
    // A remote transaction a filter keeps remote still passes, as remote edits do.
    let state = page(&with_fm("‸body"));
    let config = Config { transaction_filters: vec![rewrite(UserEvent::External, true)], ..(**state.config()).clone() };
    let state = state.reconfigure(Arc::new(config));
    let external = run(&state, TransactionSpec::edits([Edit::insert(state.doc().len(), "!")]).with_origin(Origin { user_event: Some(UserEvent::Input(Input::Type)), ..Origin::external() }));
    assert!(external.doc().to_string().starts_with("+++"));
}

#[test]
fn select_all_takes_the_page_when_folded_and_everything_when_open() {
    let state = page(&with_fm("bo‸dy"));
    assert_eq!(marked(&run(&state, select_all(&state).unwrap())), with_fm("«body»"));
    let open = page("---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24‸\n---\n\nbody");
    assert_eq!(marked(&run(&open, select_all(&open).unwrap())), format!("«{}»", with_fm("body")));
}

#[test]
fn backspace_at_the_page_start_merges_nothing() {
    assert!(structure::backspace(&page(&with_fm("‸body"))).is_none(), "folded");
    let shown = "---\ntitle: Notes\ntags: [a]\n---\n\n‸body";
    assert!(structure::backspace(&page(shown)).is_none(), "shown: merging would break the frontmatter");
    assert!(structure::backspace(&state_of(shown)).is_none(), "no host test");
    // The page's own blank lines above go, the frontmatter's stays.
    let state = page(&with_fm("\n\n‸body"));
    assert_eq!(marked(&run(&state, structure::backspace(&state).unwrap())), with_fm("‸body"));
}

#[test]
fn typing_and_opening_a_line_at_the_page_start_stay_on_the_page() {
    let state = page(&with_fm("‸body"));
    let typed = run(&state, state.replace_selection("x").with_user_event(UserEvent::Input(Input::Type)));
    assert_eq!(marked(&typed), with_fm("x‸body"));
    // Vim `O` on the first line (Obsidian 1.5.0): a line opens at the page start, the caret on it.
    let opened = run(&state, split_line(&state).unwrap());
    assert_eq!(marked(&opened), with_fm("‸\nbody"));
    assert!(opened.fold().is_some());
    // Enter makes a paragraph above, on the page.
    let entered = run(&state, structure::enter(&state).unwrap());
    assert_eq!(marked(&entered), with_fm("\n\n‸body"));
    assert!(entered.fold().is_some());
}

#[test]
fn up_on_the_first_row_opens_with_the_caret_on_the_last_property_line() {
    let state = page(&with_fm("bo‸dy\nmore"));
    let spec = up(&state).unwrap();
    assert_eq!(spec.origin.user_event, Some(UserEvent::Select(Select::Unfold)));
    let open = run(&state, spec);
    assert_eq!(open.selection().main().head(), LAST_PROPERTY);
    assert!(open.fold().is_none());
    // Before the first layout, the hard line above.
    let unlaid = move_vertically(&state, &Unlaid, false, None).unwrap();
    assert_eq!(run(&state, unlaid).selection().main().head(), LAST_PROPERTY);
}

#[test]
fn up_on_a_later_row_of_a_wrapped_first_paragraph_moves_a_row() {
    // Obsidian 1.4.9 and 1.4.10: ↑ opened the properties from anywhere in the first paragraph.
    let state = page(&with_fm("aaaaaaaaaa bbbbb‸bbbb"));
    let moved = run(&state, move_vertically(&state, &PageGrid::new(&state, 10), false, None).unwrap());
    assert!(moved.fold().is_some());
    assert_eq!(moved.selection().main().head(), FM.len() + 6);
    let moved = run(&state, move_vertically(&state, &PageGrid::new(&state, 80), false, None).unwrap());
    assert!(moved.fold().is_none(), "unwrapped, the same caret is on the first row");
}

#[test]
fn a_hosts_row_step_up_from_the_first_row_opens_where_up_does() {
    // Vim's `k` (`row_step`): ↑'s answer, with the place the host opens it at, which `open_frontmatter` goes to.
    let state = page(&with_fm("bo‸dy\nmore"));
    let head = state.selection().main().head();
    let step = row_step(&state, &PageGrid::new(&state, 80), head, false, None, false);
    assert!(step.opens);
    assert_eq!(step.at, LAST_PROPERTY);
    let open = run(&state, open_frontmatter(&state).unwrap());
    assert_eq!(open.selection().main().head(), step.at);
    assert!(open.fold().is_none());
    assert!(open_frontmatter(&open).is_none(), "open already");
    // A later row of a wrapped paragraph: a row, not the frontmatter. A selection's head never opens it.
    let state = page(&with_fm("aaaaaaaaaa bbbbb‸bbbb"));
    let head = state.selection().main().head();
    let step = row_step(&state, &PageGrid::new(&state, 10), head, false, None, false);
    assert_eq!((step.opens, step.at), (false, FM.len() + 6));
    let state = page(&with_fm("bo‸dy"));
    let head = state.selection().main().head();
    let step = row_step(&state, &PageGrid::new(&state, 80), head, false, None, true);
    assert_eq!((step.opens, step.at), (false, FM.len()), "to the page's start");
}

#[test]
fn cmd_up_twice_opens() {
    let state = page(&with_fm("body\nmo‸re"));
    let once = run(&state, move_to_document_start(&state).unwrap());
    assert_eq!(marked(&once), with_fm("‸body\nmore"));
    let twice = run(&once, move_to_document_start(&once).unwrap());
    assert_eq!(twice.selection().main().head(), LAST_PROPERTY);
    assert!(twice.fold().is_none());
}

#[test]
fn shift_up_and_page_up_never_open() {
    let state = page(&with_fm("bo‸dy"));
    let grid = PageGrid::new(&state, 80);
    for spec in [select_vertically(&state, &grid, false, None), move_vertically(&state, &grid, false, Some(45.0)), select_to_document_start(&state)] {
        let after = spec.map_or(state.clone(), |spec| run(&state, spec));
        assert!(after.fold().is_some(), "{}", marked(&after));
        assert!(after.selection().ranges().iter().all(|r| r.from() >= FM.len()));
    }
}

#[test]
fn down_past_the_closing_line_folds() {
    let state = page(&with_fm("bo‸dy"));
    let mut state = run(&state, up(&state).unwrap());
    let mut steps = 0;
    while state.fold().is_none() {
        state = run(&state, down(&state).unwrap());
        steps += 1;
        assert!(steps < 5, "down leaves the frontmatter");
    }
    assert_eq!(steps, 3, "the closing line, the empty line, the page");
    assert_eq!(state.doc().to_string(), with_fm("body"));
    assert_eq!(close_frontmatter(&state).map(|_| ()), None, "already folded");
}

#[test]
fn close_frontmatter_puts_the_caret_at_the_page_start() {
    let open = page("---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncrea‸ted: 2026-10-24\n---\n\n- item");
    let closed = run(&open, close_frontmatter(&open).unwrap());
    assert_eq!(marked(&closed), with_fm("- ‸item"));
    assert!(closed.fold().is_some());
    assert!(close_frontmatter(&page("‸plain")).is_none());
}

#[test]
fn undo_of_an_edit_made_inside_reopens() {
    let state = page(&with_fm("bo‸dy"));
    // An edit inside that keeps the frontmatter pile's own.
    let created = FM.find("24").unwrap();
    let open = run(&state, TransactionSpec::select(Selection::cursor(created)).with_user_event(UserEvent::Select(Select::Unfold)));
    let typed = run(&open, TransactionSpec::edits([Edit::replace(created..created + 2, "25")]).with_user_event(UserEvent::Input(Input::Type)));
    let folded = run(&typed, move_to_document_end(&typed).unwrap());
    assert!(folded.fold().is_some());
    let undone = undo(&folded).unwrap().state();
    assert_eq!(undone.doc().to_string(), with_fm("body"));
    assert!(undone.fold().is_none(), "undo puts the caret back inside, so the fold opens");
}

#[test]
fn external_changes_pass_the_fold() {
    let state = page(&with_fm("bo‸dy"));
    let created = FM.find("24").unwrap();
    let external = |state: &EditorState, edit: Edit| run(state, TransactionSpec::edits([edit]).with_origin(Origin::external()));
    let changed = external(&state, Edit::replace(created..created + 2, "25"));
    assert!(changed.doc().to_string().contains("2026-10-25"));
    assert!(changed.fold().is_some(), "an external change inside applies and the block stays folded");
    let close = FM.find("---\n\n").unwrap();
    let tagged = external(&state, Edit::insert(close, "tags: [x]\n"));
    assert!(tagged.fold().is_none(), "a key pile doesn't write shows the block");
    assert_eq!(tagged.page_start(), FM.len() + "tags: [x]\n".len());
}

#[test]
fn shown_frontmatter_delimiters_are_marked_faint_not_hidden() {
    use crate::decoration::{InlineDeco, InlineStyle};
    let state = state_of("---\ntitle: Notes\n---\n\nbody");
    let inline = decoration::InlineDecorations::for_block(state.doc(), 0, state.syntax().block(0).unwrap().1, &crate::reveal::Reveal::default());
    let marks: Vec<(usize, usize, InlineDeco)> = inline.set().entries().iter().map(|e| (e.from, e.to, e.value.clone())).collect();
    assert!(marks.contains(&(0, 3, InlineDeco::Mark(InlineStyle::Marker))), "{marks:?}");
    assert!(marks.contains(&(17, 20, InlineDeco::Mark(InlineStyle::Marker))), "{marks:?}");
    assert!(!marks.iter().any(|m| matches!(m.2, InlineDeco::Replace(_))), "{marks:?}");
}

/// Commands a user can run on a page, with no layout or with the page's grid.
fn command(i: usize, state: &EditorState) -> Option<TransactionSpec> {
    let grid = PageGrid::new(state, 12);
    match i {
        0 => move_char_backward(state),
        1 => move_char_forward(state),
        2 => select_char_backward(state),
        3 => move_word_backward(state),
        4 => select_word_backward(state),
        5 => move_to_paragraph_start(state),
        6 => select_to_paragraph_start(state),
        7 => move_paragraph_backward(state),
        8 => select_paragraph_backward(state),
        9 => move_to_document_start(state),
        10 => select_to_document_start(state),
        11 => select_all(state),
        12 => select_line(state),
        13 => select_word(state),
        14 => delete_char_backward(state),
        15 => delete_word_backward(state),
        16 => delete_to_paragraph_start(state),
        17 => delete_backward_by_decomposing(state),
        18 => transpose(state),
        19 => split_line(state),
        20 => insert_newline_ignoring_field_editor(state),
        21 => structure::backspace(state),
        22 => structure::enter(state),
        23 => structure::outdent(state),
        24 => move_vertically(state, &grid, false, None),
        25 => select_vertically(state, &grid, false, None),
        26 => move_vertically(state, &grid, false, Some(45.0)),
        27 => move_to_line_boundary(state, &grid, false),
        28 => delete_to_line_boundary(state, &grid, false),
        29 => move_vertically(state, &grid, true, None),
        _ => delete_char_forward(state),
    }
}

/// What the property test does next: a command, a host selection, an edit at any range, or typing.
#[derive(Clone, Debug)]
enum Step {
    Command(usize),
    Select(usize, usize),
    Replace(usize, usize),
    Type,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (0usize..31).prop_map(Step::Command),
        1 => (0usize..400, 0usize..400).prop_map(|(a, b)| Step::Select(a, b)),
        1 => (0usize..400, 0usize..400).prop_map(|(a, b)| Step::Replace(a, b)),
        1 => Just(Step::Type),
    ]
}

fn body() -> impl Strategy<Value = String> {
    let line = prop_oneof![Just(""), Just("para"), Just("- item"), Just("> quote"), Just("# Head"), Just("a b c d e f g h i j k"), Just("1. one")];
    proptest::collection::vec(line, 0..6).prop_map(|lines| lines.join("\n"))
}

proptest! {
    #![proptest_config(crate::proptest_config(256))]

    /// No command or selection change with a folded frontmatter alters a byte before the page start or puts a
    /// selection end inside it; only the opening (`Select::Unfold`) may, and undo, which isn't run here.
    #[test]
    fn a_folded_frontmatter_is_never_reached(body in body(), caret in 0usize..200, steps in proptest::collection::vec(step(), 1..25)) {
        let doc = with_fm(&body);
        let p = FM.len();
        let mut state = page(&doc);
        let caret = (p + caret % (doc.len() - p + 1)).min(doc.len());
        let caret = if state.doc().is_char_boundary(caret) { caret } else { p };
        state = run(&state, TransactionSpec::select(Selection::cursor(caret)));
        prop_assert!(state.fold().is_some());
        for step in steps {
            let len = state.doc().len();
            let clip = |x: usize| x % (len + 1);
            let spec = match step {
                Step::Command(i) => command(i, &state),
                Step::Select(a, b) => Some(TransactionSpec::select(Selection::range(clip(a), clip(b))).with_user_event(UserEvent::Select(Select::Pointer))),
                Step::Replace(a, b) => {
                    let (a, b) = (clip(a).min(clip(b)), clip(a).max(clip(b)));
                    Some(TransactionSpec::edits([Edit::replace(a..b, "x")]).with_user_event(UserEvent::Input(Input::Type)))
                }
                Step::Type => Some(state.replace_selection("y").with_user_event(UserEvent::Input(Input::Type))),
            };
            let Some(spec) = spec else { continue };
            let tr = state.update(spec);
            if tr.user_event() == Some(UserEvent::Select(Select::Unfold)) {
                continue;
            }
            state = tr.state();
            prop_assert_eq!(state.doc().slice_to_string(0..p), FM);
            prop_assert!(state.fold().is_some(), "{:?}", marked(&state));
        }
    }
}
