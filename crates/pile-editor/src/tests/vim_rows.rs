//! Vim's `j` and `k` go by display rows (Sahil, 2026-11-20: "weird behaviour of j/k when moving in the same line
//! which is long … I sometimes am able to do k and move up but not down"). A page is written a thought a line, so a
//! paragraph is one line of several rows; `j` stepped over all of them, `k` on the page's first line walked them (it
//! was the editor's ↑) and `j` on its last line did nothing. The real `pile_vim` drives the real editor here, with the
//! page's folded frontmatter, as the pad drives them; the painted caret is what's checked.

use std::sync::Arc;

use pile_markdown::{Assoc, Config, Selection};

use super::Harness;
use super::sessions::{VimKeys, vim_caret};
use crate::style::EditorStyle;

const FM: &str = "---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24\n---\n\n";
/// The end of the frontmatter's last property line.
const LAST_PROPERTY: usize = 54;
/// How far apart two carets aiming at one x can be painted: the caret lands on the nearest character, and body text's
/// widest are about this wide.
const A_CHARACTER: f32 = 16.0;
const P1: &str = "Was a good morning in terms of getting things done, slept less than 3 hours according to my watch but woke up, washed clothes, had breakfast and coffee, changed bedding, got the house cleaned up by UC and got to office before 11 (including me forgetting my keyboard and mouse :p) and then it only got busier from there.";
const P2: &str = "Feel a bit tired and churning stomach already, going to be a long day, might need a short nap in the afternoon, although the calendar for today says otherwise, so we will see how far coffee can carry the whole thing.";
const ITEM: &str = "Look at and get close to arian's designs and then make a clear prep mode indicator and a ready to start reaching out button that does not get confused with anything else on the page at all.";
const P4: &str = "The shared pipeline view is pretty stupid, the review connections queue is pretty stupid too, and the connections import and search needs to be open to members as well as the rest of the team.";

fn pile_own(front: &str) -> bool {
    front.lines().filter(|l| !l.trim().is_empty()).all(|l| l.starts_with("id: 01") || l.starts_with("created:"))
}

/// Where the caret is painted: its line (from 1) and its row in the line (from 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    line: usize,
    row: usize,
}

/// A day page as Sahil writes one (lines of several rows, a list item, a last line), under Vim's Normal mode.
struct Page {
    h: Harness,
    vim: VimKeys,
    body: String,
}

impl Page {
    fn new() -> Page {
        let body = format!("{P1}\n\n{P2}\n\n- {ITEM}\n\n{P4}");
        let config = Config { own_frontmatter: Some(Arc::new(pile_own)), ..Config::default() };
        let style = EditorStyle { max_width: None, ..EditorStyle::default() };
        let mut h = Harness::build(&format!("{FM}{body}"), 835., 900., style, config);
        h.select(Selection::cursor(FM.len()));
        let vim = VimKeys::new(None, &mut h);
        Page { h, vim, body }
    }

    /// Where line `n` (from 1) starts in the body.
    fn line(&self, n: usize) -> usize {
        self.body.split('\n').take(n - 1).map(|l| l.len() + 1).sum()
    }

    /// The painted y of the caret at body offset `at`.
    fn y(&mut self, at: usize) -> f32 {
        f32::from(self.h.caret(FM.len() + at, Assoc::After).center().y)
    }

    /// Where each row of the line holding body offset `at` starts.
    fn rows(&mut self, at: usize) -> Vec<usize> {
        let ls = self.body[..at].rfind('\n').map_or(0, |n| n + 1);
        let le = self.body[at..].find('\n').map_or(self.body.len(), |n| at + n);
        let (mut starts, mut y) = (vec![ls], self.y(ls));
        let stops: Vec<usize> = (ls..=le).filter(|&p| self.body.is_char_boundary(p)).collect();
        for p in stops {
            let ny = self.y(p);
            if (ny - y).abs() > 4. {
                starts.push(p);
                y = ny;
            }
        }
        starts
    }

    /// Vim's caret, fresh (nothing aimed at), on the character at body offset `at`, as Vim's own motions leave it.
    fn put(&mut self, at: usize) {
        self.vim = VimKeys::new(None, &mut self.h);
        self.h.select(vim_caret(FM.len() + at));
    }

    fn keys(&mut self, keys: &str) {
        self.vim.keys(&mut self.h, keys);
    }

    /// The caret as painted, or `None` while the frontmatter is open (the caret is in it).
    fn at(&mut self) -> Option<Place> {
        if !self.h.read(|ed| ed.frontmatter_folded()) {
            return None;
        }
        let main = self.h.main();
        let at = main.head() - FM.len();
        let painted = f32::from(self.h.caret(main.head(), main.assoc().unwrap_or(Assoc::After)).center().y);
        let starts = self.rows(at);
        let nearest = |p: &mut Page, r: usize| (p.y(starts[r]) - painted).abs();
        let row = (0..starts.len()).min_by(|&a, &b| nearest(self, a).total_cmp(&nearest(self, b))).unwrap_or(0);
        Some(Place { line: self.body[..at].matches('\n').count() + 1, row: row + 1 })
    }

    fn place(&mut self) -> Place {
        self.at().expect("the caret is on the page")
    }

    /// The painted caret's x.
    fn x(&mut self) -> f32 {
        let main = self.h.main();
        f32::from(self.h.caret(main.head(), main.assoc().unwrap_or(Assoc::After)).origin.x)
    }

    /// The caret's (line, row) after `keys` from where it is.
    fn go(&mut self, keys: &str) -> (usize, usize) {
        self.keys(keys);
        let p = self.place();
        (p.line, p.row)
    }
}

/// `j` walks the rows of a line and `k` retraces them, the caret keeping its x, and a line's last row goes on to the
/// next line: no key crosses a paragraph in one step.
#[test]
fn j_and_k_walk_the_rows_of_a_long_line_and_retrace_them() {
    let mut p = Page::new();
    let rows = p.rows(0);
    assert_eq!(rows.len(), 4, "the page's first line is four rows: {rows:?}");
    p.put(rows[0] + 10);
    let x0 = p.x();
    assert_eq!((p.place().line, p.place().row), (1, 1));
    for row in 2..=4 {
        assert_eq!(p.go("j"), (1, row), "j goes down a row");
        assert!((p.x() - x0).abs() < A_CHARACTER, "row {row}: x {} vs {x0}", p.x());
    }
    assert_eq!(p.go("j"), (2, 1), "the last row's j leaves the line, onto the blank one");
    assert_eq!(p.go("j"), (3, 1), "and then the next line's first row");
    for (line, row) in [(2, 1), (1, 4), (1, 3), (1, 2), (1, 1)] {
        assert_eq!(p.go("k"), (line, row), "k retraces");
    }
    assert!((p.x() - x0).abs() < A_CHARACTER, "back at the x it started from");
    // The arrows are the same keys.
    assert_eq!(p.go("<down>"), (1, 2));
    assert_eq!(p.go("<up>"), (1, 1));
}

/// A Vim caret on a row's first character is painted on that row and moves exactly one row up, as it does down: it
/// was taken for the end of the row above, so `k` went up two rows (or opened the frontmatter) and `j` one.
#[test]
fn a_caret_on_a_rows_first_character_goes_one_row_up_and_one_down() {
    let mut p = Page::new();
    let p2 = p.line(3);
    let rows = p.rows(p2);
    assert_eq!(rows.len(), 3, "the middle paragraph is three rows: {rows:?}");
    for (r, &start) in rows.iter().enumerate().skip(1) {
        p.put(start);
        assert_eq!((p.place().line, p.place().row), (3, r + 1), "painted on the row it starts");
        assert_eq!(p.go("k"), (3, r), "row {} up", r + 1);
        p.put(start);
        let down = if r + 1 < rows.len() { (3, r + 2) } else { (4, 1) };
        assert_eq!(p.go("j"), down, "row {} down", r + 1);
    }
    // The page's first line: from its second row's first character `k` is its first row, not the frontmatter.
    let first = p.rows(0);
    p.put(first[1]);
    assert_eq!(p.go("k"), (1, 1));
    p.keys("k");
    assert!(p.at().is_none(), "and from the first row the frontmatter opens");
}

/// `k` up out of the page's first row opens the frontmatter, the caret on the last character of its last property
/// line (Normal mode's block never stands past a line's end), and `j` comes back to the page's first row, which folds
/// it again. Lines never go above the page.
#[test]
fn k_from_the_first_row_opens_the_frontmatter_and_j_comes_back() {
    let mut p = Page::new();
    p.put(10);
    p.keys("k");
    assert!(p.at().is_none(), "the frontmatter is open, the caret in it");
    assert_eq!(p.h.main().head(), LAST_PROPERTY - 1, "on its last character");
    // The closing `---`, the empty line, then the page's first row.
    p.keys("jj");
    assert!(p.at().is_none());
    p.keys("j");
    assert_eq!((p.place().line, p.place().row), (1, 1));
    assert!(p.h.read(|ed| ed.frontmatter_folded()), "folded again");
    // From a later row it's a row.
    let rows = p.rows(0);
    p.put(rows[2] + 5);
    assert_eq!(p.go("k"), (1, 2));
    // A count, an operator and Visual Line mode are lines, and the first line has none above it.
    p.put(10);
    p.keys("3kdkVk<escape>");
    assert!(p.at().is_some(), "the frontmatter stays folded");
    assert_eq!(p.h.text(), format!("{FM}{}", p.body), "and none of it is deleted");
}

/// `j` on the last line goes down its rows and ends on its last character; it is never a dead key with rows below.
#[test]
fn j_on_the_last_line_goes_down_its_rows_and_ends_on_the_last_character() {
    let mut p = Page::new();
    let last = p.line(7);
    let rows = p.rows(last);
    assert_eq!(rows.len(), 2, "the last line is two rows: {rows:?}");
    p.put(rows[0] + 10);
    let x0 = p.x();
    assert_eq!(p.go("j"), (7, 2), "a row below: it moves");
    let end = p.h.text().len() - 1;
    p.keys("j");
    assert_eq!(p.h.main().head(), end, "the last row: the last character, not past it");
    p.keys("j");
    assert_eq!(p.h.main().head(), end, "at the end: nowhere to go");
    assert_eq!(p.go("k"), (7, 1), "k goes up a row");
    assert!((p.x() - x0).abs() < A_CHARACTER, "to the x it aimed at before the end");
}

/// After `$` the caret stays at the ends of the rows: on each row's last character (its trailing space), never on
/// the next row's first, which is where the scan's answer for an x past the end of a row stands.
#[test]
fn after_dollar_k_and_j_stay_at_the_ends_of_the_rows() {
    let mut p = Page::new();
    let rows = p.rows(0);
    p.put(rows[0] + 3);
    assert_eq!(p.go("$"), (1, 4), "the line's last character");
    for r in [3, 2, 1] {
        assert_eq!(p.go("k"), (1, r), "k from the end goes to the end of the row above");
        assert_eq!(p.h.main().head() - FM.len(), rows[r] - 1, "on its last character");
    }
    for r in [2, 3] {
        assert_eq!(p.go("j"), (1, r));
        assert_eq!(p.h.main().head() - FM.len(), rows[r] - 1);
    }
}

/// After a click, `j` and `k` aim at the clicked x, not at where the last `j` or `k` had been aiming.
#[test]
fn after_a_click_j_and_k_aim_at_the_new_column() {
    let mut p = Page::new();
    let p2 = p.line(3);
    let rows = p.rows(p2);
    p.put(rows[0] + 60);
    let far = p.x();
    p.keys("j");
    assert_eq!(p.place().row, 2);
    // A click near the start of the first row (a caret with no side, as a host sets it).
    p.h.select(Selection::cursor(FM.len() + rows[0] + 4));
    let near = p.x();
    assert!(far - near > 100.0, "the click is well to the left: {near} vs {far}");
    p.keys("j");
    assert_eq!(p.place().row, 2);
    assert!((p.x() - near).abs() < A_CHARACTER, "j aims at the click's x: {} vs {near}", p.x());
    p.keys("k");
    assert_eq!(p.place().row, 1);
    assert!((p.x() - near).abs() < A_CHARACTER, "and k: {} vs {near}", p.x());
}

/// Normal mode's caret is on a character after every row step: into a shorter last row, and at the document's end.
#[test]
fn row_steps_land_on_a_character() {
    let mut p = Page::new();
    let p2 = p.line(3);
    let rows = p.rows(p2);
    let line_end = FM.len() + p2 + P2.len();
    // The right end of the row above the paragraph's last row, which doesn't reach as far.
    p.put(rows[2] - 3);
    p.keys("j");
    assert_eq!(p.place().row, 3);
    assert_eq!(p.h.main().head(), line_end - 1, "on the paragraph's last character, not at its end");
    // And back up, aiming at the same x.
    p.keys("k");
    assert_eq!(p.place().row, 2);
}

/// A count or an operator makes `j` and `k` lines; `gj` and `gk` are rows whatever the count.
#[test]
fn a_count_or_an_operator_is_lines_and_gj_counts_rows() {
    let mut p = Page::new();
    let rows = p.rows(0);
    p.put(rows[1] + 10);
    assert_eq!(p.go("2j").0, 3, "two lines down from the first line: the blank one, then the next");
    p.put(rows[0] + 10);
    assert_eq!(p.go("3gj"), (1, 4), "three rows down the same line");
    assert_eq!(p.go("gk"), (1, 3));
    // `dj` takes whole lines, whatever the rows.
    p.put(rows[0] + 10);
    p.keys("dj");
    let text = p.h.text();
    assert!(!text.contains(P1) && text.contains(P2), "the first line goes, and the blank one with it, no more");
}

/// Visual mode's head goes by rows too, and the selection keeps its anchor.
#[test]
fn visual_mode_moves_its_head_by_rows() {
    let mut p = Page::new();
    let rows = p.rows(0);
    p.put(rows[0] + 10);
    p.keys("vj");
    let main = p.h.main();
    assert_eq!(main.anchor(), FM.len() + rows[0] + 10);
    // The head is after the last character selected.
    let last = main.head() - FM.len() - 1;
    assert!((rows[1]..rows[2]).contains(&last), "the second row: {last} in {rows:?}");
    p.keys("jj");
    let last = p.h.main().head() - FM.len() - 1;
    assert!(last >= rows[3], "the fourth: {last} in {rows:?}");
    p.keys("k");
    let last = p.h.main().head() - FM.len() - 1;
    assert!((rows[2]..rows[3]).contains(&last), "and one up again: {last} in {rows:?}");
}
