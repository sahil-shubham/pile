//! Vim's `j` and `k` by display rows in the real window (Sahil, 2026-11-20, after his feedback of 2026-11-12: "weird
//! behaviour of j/k when moving in the same line which is long … I sometimes am able to do k and move up but not
//! down"). A day page is written a thought a line, so its first and last lines are several rows each: `k` on the
//! first used to walk them (it was the editor's ↑, which opens the frontmatter from the first row) while `j` jumped
//! to the next line, and `j` on the last did nothing. `pile-editor`'s `tests::vim_rows` checks the steps themselves
//! against the painted caret; this is the pad's part: the rows it gives Vim, the frontmatter it opens, the side of
//! the caret it places.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    body: String,
    row_height: f32,
    _dir: tempfile::TempDir,
}

/// `n` bytes of `seed`, repeated.
fn para(seed: &str, n: usize) -> String {
    let mut s = String::new();
    while s.len() < n {
        s.push_str(seed);
        s.push(' ');
    }
    s.truncate(n);
    s.trim_end().to_owned()
}

/// A day page like Sahil's of 2026-11-12: a first line of several rows, two more lines, and a last line of several
/// rows with no line break after it.
fn body() -> String {
    let first = para("Was a good morning in terms of getting things done,", 280);
    let second = para("Feel a bit tired and churning stomach already,", 300);
    let third = para("setup the access logs and the budget policies", 250);
    let last = para("The shared pipeline view is pretty stupid,", 280);
    format!("{first}\n\n{second}\n\n- {third}\n\n{last}")
}

fn launch(cx: &mut TestAppContext) -> App<'_> {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let body = body();
    let mut page = Page::day(day_of(&now()));
    page.set_body(body.clone());
    std::fs::write(pile.day_page(day_of(&now())), page.text()).unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    let (window, pad) = (main.window, main.pad);
    cx.run_until_parked();
    let mut app = App { cx, window, pad, body, row_height: 0., _dir: dir };
    app.wait(100);
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(50);
    app.row_height = app.cx.update(|cx| app.pad.read(cx).row_height(cx)).map(f32::from).expect("laid out");
    app
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(90);
    }

    /// Types `typed` a character at a time, as Vim keys: `83l`.
    fn type_keys(&mut self, typed: &str) {
        let keys: Vec<String> = typed.chars().map(String::from).collect();
        self.keys(&keys.join(" "));
    }

    fn caret(&mut self) -> usize {
        self.cx.update(|cx| self.pad.read(cx).caret(cx))
    }

    fn frontmatter_open(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).frontmatter_open(cx))
    }

    /// A click: the caret put there from outside Vim.
    fn click(&mut self, at: usize) {
        let pad = self.pad.clone();
        self.cx.update(|cx| pad.update(cx, |pad, cx| pad.set_selection(at..at, cx)));
        self.wait(50);
    }

    fn top(&mut self, at: usize) -> f32 {
        let bounds = self.cx.update(|cx| self.pad.read(cx).bounds_at(at, cx));
        f32::from(bounds.unwrap_or_else(|| panic!("{at} isn't laid out")).top())
    }

    /// Where each row of the line holding body offset `at` starts.
    fn rows(&mut self, at: usize) -> Vec<usize> {
        let start = self.body[..at].rfind('\n').map_or(0, |n| n + 1);
        let end = self.body[at..].find('\n').map_or(self.body.len(), |n| at + n);
        let (mut starts, mut top) = (vec![start], self.top(start));
        let stops: Vec<usize> = (start..=end).filter(|&i| self.body.is_char_boundary(i)).collect();
        for i in stops {
            let t = self.top(i);
            if (t - top).abs() > self.row_height / 2. {
                starts.push(i);
                top = t;
            }
        }
        starts
    }

    /// The caret's line (from 1) and its row in it (from 1), where it is drawn.
    fn place(&mut self) -> (usize, usize) {
        let at = self.caret();
        let start = self.body[..at].rfind('\n').map_or(0, |n| n + 1);
        let (caret, first) = (self.top(at), self.top(start));
        let line = self.body[..at].matches('\n').count() + 1;
        (line, ((caret - first) / self.row_height).round() as usize + 1)
    }

    /// The place after pressing `keys`.
    fn go(&mut self, keys: &str) -> (usize, usize) {
        self.keys(keys);
        self.place()
    }
}

/// The page's first line: `k` goes up its rows and from the first opens the frontmatter, `j` goes down them, and
/// the frontmatter folds again when the caret comes back to the page.
#[gpui_kit::test]
fn j_and_k_walk_the_first_line_and_k_from_its_first_row_opens_the_frontmatter(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let rows = app.rows(0);
    assert_eq!(rows.len(), 4, "the page's first line is four rows: {rows:?}");
    app.click(rows[2] + 10);
    assert_eq!(app.place(), (1, 3));
    assert_eq!(app.go("k"), (1, 2), "k goes up a row, in the same line");
    assert_eq!(app.go("k"), (1, 1));
    assert!(!app.frontmatter_open());
    app.keys("k");
    assert!(app.frontmatter_open(), "k from the first row goes up into the frontmatter");
    // The closing `---`, the empty line, then the page's first row, and the frontmatter folds.
    app.keys("j j");
    assert!(app.frontmatter_open());
    app.keys("j");
    assert!(!app.frontmatter_open(), "folded again");
    assert_eq!(app.place(), (1, 1));
    for row in 2..=4 {
        assert_eq!(app.go("j"), (1, row), "j goes down a row of the same line");
    }
    assert_eq!(app.go("j"), (2, 1), "and from the last row on to the next line");
}

/// The page's last line: `j` goes down its rows and ends on its last character, where it used to do nothing.
#[gpui_kit::test]
fn j_on_the_last_line_goes_down_its_rows_and_ends_on_its_last_character(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let last = app.body.rfind("\n\n").unwrap() + 2;
    let rows = app.rows(last);
    assert_eq!(rows.len(), 4, "the last line is four rows: {rows:?}");
    app.click(rows[0] + 10);
    for row in 2..=4 {
        assert_eq!(app.go("j"), (7, row), "j goes down a row");
    }
    let end = app.body.len() - 1;
    app.keys("j");
    assert_eq!(app.caret(), end, "from the last row: the last character");
    app.keys("j");
    assert_eq!(app.caret(), end, "and there nowhere to go");
    assert_eq!(app.go("k"), (7, 3), "k goes up a row from there");
}

/// A caret Vim puts on a row's first character is on that row for the editor's own keys too: ⌘← goes to the start of
/// the row the caret is on, which it is already. A caret with no side was taken for the end of the row above, and ⌘←
/// went to that row's start.
#[gpui_kit::test]
fn a_vim_caret_on_a_rows_first_character_is_on_that_row(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let rows = app.rows(0);
    // Vim's own motion puts the caret there: `0` on the first line, then as many characters right as the row starts
    // after.
    app.click(rows[0] + 5);
    app.type_keys("0");
    app.type_keys(&format!("{}l", rows[1]));
    assert_eq!(app.caret(), rows[1]);
    assert_eq!(app.place(), (1, 2), "drawn on the second row");
    app.keys("cmd-left");
    assert_eq!(app.caret(), rows[1], "⌘← goes to where that row starts: here");
    // And k goes up one row from there, to the first.
    assert_eq!(app.go("k"), (1, 1));
}
