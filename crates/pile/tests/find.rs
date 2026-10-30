//! The find bar through a real (headless) window and the real key bindings (`e7/modes-find.md` §3.10 #18–#23):
//! ⌘F seeds from the selection; Enter, ⇧Enter, ⌘G and ⇧⌘G cycle and wrap; ⌥⌘F shows the replace field, ⌥⌘Enter
//! replaces every match in one undo step; Esc closes and the page has the caret on the match; ⌘E then ⌘G with the
//! bar closed; the find pasteboard both ways; Vim's `/bold text` finds `**bold** text`; Vim's search highlights as
//! ⌘F's does (while typed, after Enter, `n`/`N`, `:noh`, Esc) with its count in the title bar, and ⌘F shows its
//! query; `dn` before the search text is made keeps its operator; private mode counts the real text; Help →
//! Keyboard Shortcuts lists Edit → Find's keys.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, ClipboardItem, Entity, TestAppContext};
use pile::pad::Pad;
use pile_core::PileDir;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    _dir: tempfile::TempDir,
}

fn launch(cx: &mut TestAppContext) -> App<'_> {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    cx.update(pile::set_menus);
    App { cx, window: main.window, pad: main.pad, _dir: dir }
}

impl App<'_> {
    fn wait(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(16));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait();
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn selection(&mut self) -> std::ops::Range<usize> {
        self.cx.update(|cx| self.pad.read(cx).selection(cx))
    }

    fn select(&mut self, range: std::ops::Range<usize>) {
        self.cx.update(|cx| self.pad.update(cx, |pad, cx| pad.set_selection(range, cx)));
        self.wait();
    }

    fn open(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).find_open())
    }

    fn label(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).find_label(cx))
    }

    fn page_focused(&mut self) -> bool {
        let (pad, window) = (self.pad.clone(), self.window);
        self.cx.update(|cx| window.update(cx, |_, window, cx| pad.read(cx).editor_focused(window, cx))).unwrap()
    }

    /// Writes `text` on a fresh page, the caret at its start.
    fn page(&mut self, text: &str) {
        self.input(text);
        self.select(0..0);
    }
}

const PAGE: &str = "Some **bold** text and more bold text, then bold text again.";

fn nth(text: &str, needle: &str, n: usize) -> usize {
    text.match_indices(needle).nth(n).unwrap_or_else(|| panic!("{needle:?} #{n} in {text:?}")).0
}

#[gpui_kit::test]
fn cmd_f_seeds_from_the_selection_and_enter_and_cmd_g_cycle_and_wrap(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    let body = app.body();
    let first = nth(&body, "bold", 0);
    app.select(first..first + 4);
    app.keys("cmd-f");
    assert!(app.open());
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).find_text(cx)), Some("bold".to_owned()), "seeded from the selection");
    assert_eq!(app.label(), "1 of 3");
    assert!(!app.page_focused(), "the query field has the caret");
    let at = |app: &mut App, n: usize| {
        let s = nth(&app.body(), "bold", n);
        s..s + 4
    };
    app.keys("enter");
    assert_eq!(app.selection(), at(&mut app, 1), "Enter: the next match");
    app.keys("enter");
    assert_eq!(app.selection(), at(&mut app, 2));
    app.keys("enter");
    assert_eq!(app.selection(), at(&mut app, 0), "wraps");
    app.keys("shift-enter");
    assert_eq!(app.selection(), at(&mut app, 2), "⇧Enter wraps back");
    app.keys("cmd-g");
    assert_eq!(app.selection(), at(&mut app, 0));
    app.keys("cmd-shift-g");
    assert_eq!(app.selection(), at(&mut app, 2));
    assert_eq!(app.label(), "3 of 3");
    // Typing the query moves nothing: the count follows, the selection stays.
    app.keys("cmd-a");
    app.input("bold text");
    assert_eq!(app.label(), "1 of 3", "\"bold text\" through the markers, counted again from where the bar opened");
    app.input("zzz");
    assert_eq!(app.label(), "No results");
    assert_eq!(app.selection(), at(&mut app, 2));
    app.keys("escape");
    assert!(!app.open() && app.page_focused(), "Esc closes and the page has the caret");
    assert_eq!(app.selection(), at(&mut app, 2), "with no match, the selection stays");
}

#[gpui_kit::test]
fn alt_cmd_f_shows_replace_and_replace_all_is_one_undo_step(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.keys("alt-cmd-f");
    assert!(app.cx.update(|cx| app.pad.read(cx).find_replacing()), "the replace row shows");
    app.input("bold text");
    assert_eq!(app.label(), "1 of 3");
    app.keys("tab");
    app.input("brave words");
    app.keys("alt-cmd-enter");
    assert_eq!(app.body(), "Some **brave words** and more brave words, then brave words again.");
    app.keys("escape");
    assert!(app.page_focused());
    app.keys("cmd-z");
    assert_eq!(app.body(), PAGE, "one undo step");
}

#[gpui_kit::test]
fn esc_selects_the_current_match_and_cmd_e_then_cmd_g_works_with_the_bar_closed(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.keys("cmd-f");
    app.input("bold text");
    app.keys("escape");
    let body = app.body();
    assert_eq!(app.selection().start, nth(&body, "bold", 0), "Esc selects the current match");
    assert!(app.page_focused());
    let then = nth(&body, "then", 0);
    app.select(then..then + 4);
    app.keys("cmd-e");
    assert!(!app.open(), "⌘E doesn't open the bar");
    let pasteboard = app.cx.update(|cx| cx.read_from_find_pasteboard().and_then(|i| i.text()));
    assert_eq!(pasteboard.as_deref(), Some("then"), "the find pasteboard has it");
    app.select(0..0);
    app.keys("cmd-g");
    assert_eq!(app.selection(), then..then + 4, "⌘G with the bar closed");
}

#[gpui_kit::test]
fn the_find_pasteboard_seeds_cmd_g(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.cx.update(|cx| cx.write_to_find_pasteboard(ClipboardItem::new_string("again".to_owned())));
    app.keys("cmd-g");
    let at = nth(&app.body(), "again", 0);
    assert_eq!(app.selection(), at..at + 5, "another app's ⌘E, then ⌘G here");
    app.keys("cmd-f");
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).find_text(cx)), Some("again".to_owned()));
}

#[gpui_kit::test]
fn vim_slash_finds_what_the_page_shows(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait();
    app.keys("escape");
    app.keys("/ b o l d space t e x t enter");
    let body = app.body();
    assert_eq!(app.selection().start, nth(&body, "bold", 0), "`/bold text` lands on `**bold** text`");
    app.keys("n");
    assert_eq!(app.selection().start, nth(&body, "bold", 1));
    // ⌘F's query becomes `n`'s.
    app.keys("cmd-f");
    app.input("again");
    app.keys("escape");
    app.select(0..0);
    app.keys("n");
    assert_eq!(app.selection().start, nth(&body, "again", 0));
}

impl App<'_> {
    /// What the title bar says for Vim (`Pad::vim_line`).
    fn vim_line(&mut self) -> Option<String> {
        self.cx.update(|cx| self.pad.read(cx).vim_line(cx).map(|(line, _)| line))
    }

    fn painted(&mut self) -> pile_editor::Painted {
        self.cx.update(|cx| self.pad.read(cx).search_painted(cx))
    }

    /// Vim keys on, in Normal mode.
    fn vim(&mut self) {
        self.cx.dispatch_action(self.window, pile::ToggleVim);
        self.wait();
        self.keys("escape");
    }
}

const SUN: &str = "The sun rose. A sun hat.\nMore sun later, sunny.";

/// Vim's `/` highlights as ⌘F does (Sahil: "the vim search doesn't have the same highlight feeling that cmd F
/// does"): every match while the pattern is typed, the one it would land on current, the caret staying, the count
/// where Vim shows its command line; after Enter they stay, `n` and `N` move the current one, `:noh` clears them,
/// and Esc while typing clears them with the caret where it was.
#[gpui_kit::test]
fn vim_search_highlights_as_cmd_f_does(cx: &mut TestAppContext) {
    use pile_editor::Painted;
    let mut app = launch(cx);
    app.page(SUN);
    app.vim();
    app.keys("/ s u");
    assert_eq!(app.painted(), Painted::All, "every match while the pattern is typed");
    assert_eq!(app.vim_line().as_deref(), Some("/su  1 of 4"));
    assert_eq!(app.selection(), 0..0, "the caret stays");
    assert!(!app.open(), "no find bar: the page shows it");
    app.keys("n enter");
    let body = app.body();
    assert_eq!(app.selection().start, nth(&body, "sun", 0));
    assert_eq!(app.painted(), Painted::All, "they stay after Enter (hlsearch)");
    assert_eq!(app.vim_line().as_deref(), Some("/sun  1 of 4"));
    app.keys("n");
    assert_eq!(app.selection().start, nth(&body, "sun", 1));
    assert_eq!(app.vim_line().as_deref(), Some("/sun  2 of 4"));
    app.keys("N");
    assert_eq!(app.vim_line().as_deref(), Some("/sun  1 of 4"));
    app.keys("j");
    assert_eq!(app.vim_line(), None, "the count goes with the next key that isn't a search");
    assert_eq!(app.painted(), Painted::All, "the highlights don't");
    app.keys(": n o h enter");
    assert_eq!(app.painted(), Painted::None, "`:noh` clears them");
    assert_eq!(app.vim_line(), None);
    app.keys("n");
    assert_eq!(app.painted(), Painted::All, "`n` shows them again");
    let at = app.selection();
    app.keys("/ l a t");
    assert_eq!(app.vim_line().as_deref(), Some("/lat  1 of 1"));
    app.keys("escape");
    assert_eq!(app.painted(), Painted::None, "Esc clears them");
    assert_eq!(app.selection(), at, "and the caret is where it was");
    app.keys("/ m o o n enter");
    assert_eq!(app.vim_line().as_deref(), Some("/moon  No results"));
    let found = app.cx.update(|cx| app.pad.read(cx).vim_line(cx).unwrap().1);
    assert!(!found, "said in the danger colour, as the bar's");
    assert_eq!(app.selection(), at);
}

/// Esc in Normal mode clears the search's highlights as `:noh` does (Sahil: "multiple escapes doesn't clear the
/// highlight ever"); the pattern stays, so `n` brings them back. An Esc dropping a pending operator only drops it,
/// and ⌘F's bar, opened over Vim's search, still closes on Esc.
#[gpui_kit::test]
fn vim_escape_in_normal_mode_clears_the_highlights(cx: &mut TestAppContext) {
    use pile_editor::Painted;
    let mut app = launch(cx);
    app.page(SUN);
    app.vim();
    app.keys("/ s u n enter");
    assert_eq!(app.painted(), Painted::All);
    app.keys("d escape");
    assert_eq!(app.painted(), Painted::All, "an Esc dropping the operator leaves them");
    app.keys("escape");
    assert_eq!(app.painted(), Painted::None, "Esc clears them");
    app.keys("escape escape");
    assert_eq!(app.painted(), Painted::None);
    app.keys("n");
    assert_eq!(app.painted(), Painted::All, "`n` shows them again");
    assert_eq!(app.vim_line().as_deref(), Some("/sun  2 of 4"));
    app.keys("cmd-f");
    assert!(app.open());
    app.keys("escape");
    assert!(!app.open(), "Esc closes the bar");
    app.keys("escape");
    assert_eq!(app.painted(), Painted::None);
}

/// One session: ⌘F after a Vim search shows its pattern, with its smartcase (a capital makes case matter), and the
/// same count; back on the page, Vim's `/` takes the page's highlights again.
#[gpui_kit::test]
fn cmd_f_shows_vims_search(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page("Sun and sun, sun.");
    app.vim();
    app.keys("/ S u n enter");
    assert_eq!(app.label(), "1 of 1", "a capital: case matters");
    app.keys("cmd-f");
    assert!(app.open());
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).find_text(cx)).as_deref(), Some("Sun"));
    assert_eq!(app.label(), "1 of 1", "the bar takes Vim's case too");
    app.input("x");
    app.keys("escape");
    assert!(!app.open());
    // Back on the page, Vim's `/` searches from the caret with the page's highlights.
    app.select(0..0);
    app.keys("/ s u");
    assert_eq!(app.painted(), pile_editor::Painted::All);
    assert_eq!(app.vim_line().as_deref(), Some("/su  2 of 3"), "from the caret: the first after it");
}

impl App<'_> {
    /// A page whose search text is stale, with `two` as Vim's search: `ne two three two`, the caret at its start.
    /// The edit made the search text stale, and nothing searches the page again with the highlights cleared.
    fn stale_page(&mut self) {
        self.page("one two three two");
        self.vim();
        self.keys("/ t w o enter : n o h enter 0 x");
        assert_eq!(self.body(), "ne two three two");
    }

    /// Keys pressed with nothing run in between: the background's work waits for `wait`.
    fn press(&mut self, keys: &[&str]) {
        for key in keys {
            self.cx.dispatch_keystroke(self.window, gpui_kit::Keystroke::parse(key).unwrap());
        }
    }
}

/// `dn` (or `d/word`) before the page's search text is made: the operator waits for it and applies when it lands (it
/// used to move the caret and drop the `d`).
#[gpui_kit::test]
fn dn_before_the_search_text_is_made_keeps_its_operator(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.stale_page();
    app.press(&["d", "n"]);
    assert_eq!(app.body(), "ne two three two", "the delete waits for the search text");
    app.wait();
    assert_eq!(app.body(), "two three two", "and runs when it lands");
    assert_eq!(app.selection(), 0..0);
}

/// A key typed before the search text lands makes it at once (review P2: nothing queued, nothing to bound): `dn`
/// runs, then the key.
#[gpui_kit::test]
fn a_key_while_dn_waits_runs_after_it(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.stale_page();
    app.press(&["d", "n", "x"]);
    assert_eq!(app.body(), "wo three two", "`dn`, then `x`, before anything in the background ran");
}

/// ⌘G pressed while `dn` waits runs after it (review P1): `dn` deletes from where the caret was, then ⌘G steps the
/// session `dn` left: its first ⌘G selects the current match (the one at the caret, as with the bar), the next goes on.
#[gpui_kit::test]
fn cmd_g_while_dn_waits_runs_after_it(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.stale_page();
    app.press(&["d", "n", "cmd-g"]);
    app.wait();
    let body = app.body();
    assert_eq!(body, "two three two", "deleted from the caret's place, not from where ⌘G went");
    assert_eq!(app.selection(), 0..3, "then ⌘G selected the match `dn` landed on");
    app.keys("cmd-g");
    let next = nth(&body, "two", 1);
    assert_eq!(app.selection(), next..next + 3, "and the next");
}

/// A key typed into another field while `dn` waits (⌘F's query here) goes to that field, after `dn` has run on the
/// page (review P1): nothing typed is replayed later into whatever has the focus then.
#[gpui_kit::test]
fn a_key_into_another_field_while_dn_waits_stays_there(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.stale_page();
    app.press(&["d", "n"]);
    app.keys("cmd-f");
    app.input("x");
    assert_eq!(app.body(), "two three two", "`dn` ran on the page");
    assert!(app.open());
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).find_text(cx)).as_deref(), Some("x"), "`x` is the bar's");
}

/// Keys after a waiting `cn` keep their own times (review P2): `j`, then `k` seconds later, is typed, not the
/// writer's `jk` escape.
#[gpui_kit::test]
fn keys_after_a_waiting_search_keep_their_times(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let config = pile_vim::config::Config::parse(pile_vim::config::Syntax::Vimscript, "inoremap jk <Esc>", std::path::Path::new("/vimrc"));
    app.cx.update(|cx| cx.set_global(pile::vim_config::VimConfig(std::sync::Arc::new(config))));
    app.stale_page();
    app.press(&["c", "n", "j"]);
    app.cx.executor().advance_clock(Duration::from_secs(3));
    app.press(&["k"]);
    app.wait();
    assert_eq!(app.body(), "jktwo three two", "slower than timeoutlen: typed");
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).vim_mode()), Some(pile_vim::Mode::Insert));
}

/// A click elsewhere while `dn` waits ends it, as a click ends Vim's pending operator: nothing is deleted when the
/// search text lands.
#[gpui_kit::test]
fn a_click_while_dn_waits_ends_it(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.stale_page();
    app.press(&["d", "n"]);
    app.select(7..7);
    assert_eq!(app.body(), "ne two three two");
    assert_eq!(app.vim_line(), None, "`dn` no longer pending");
    app.keys("x");
    assert_eq!(app.body(), "ne two hree two", "the next key is a command of its own");
}

#[gpui_kit::test]
fn private_mode_counts_the_real_text(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.keys("ctrl-cmd-p");
    app.keys("cmd-f");
    app.input("bold");
    assert_eq!(app.label(), "1 of 3", "the real text is searched while the page shows made-up words");
    app.keys("ctrl-cmd-p");
}

#[gpui_kit::test]
fn keyboard_shortcuts_lists_edit_find(cx: &mut TestAppContext) {
    let app = launch(cx);
    let sections = app.cx.update(|cx| pile::shortcuts::sections(cx));
    let keys = |title: &str, what: &str| -> Vec<String> {
        let section = sections.iter().find(|s| s.title.as_ref() == title).unwrap_or_else(|| panic!("no {title}"));
        section.rows.iter().find(|r| r.what.as_ref() == what).unwrap_or_else(|| panic!("no {what} in {title}")).keys.clone()
    };
    assert_eq!(keys("Edit", "Find…"), ["⌘F"]);
    assert_eq!(keys("Edit", "Find and Replace…"), ["⌥⌘F"]);
    assert_eq!(keys("Edit", "Find Next"), ["⌘G"]);
    assert_eq!(keys("Edit", "Find Previous"), ["⌘⇧G"]);
    assert_eq!(keys("Edit", "Use Selection for Find"), ["⌘E"]);
    assert_eq!(keys("Find bar", "Replace every match"), ["⌥⌘↩"]);
}

/// ⌘F, ⌘G and ⌘E typed in another field over the page (the picker here; Settings and the agent setup the same
/// way) are that field's, not the page's find bar (review P2).
#[gpui_kit::test]
fn find_keys_in_the_picker_leave_the_find_bar_alone(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.keys("cmd-p");
    assert!(app.cx.update(|cx| app.pad.read(cx).quick_open_panel().is_some()), "the picker is open");
    app.keys("cmd-f");
    assert!(!app.open(), "⌘F in the picker doesn't open the page's bar behind it");
    let before = app.selection();
    app.keys("cmd-g");
    assert_eq!(app.selection(), before);
}

/// The bar has a visible close, for a finger and the mouse: it closes as Esc does (review P2).
#[gpui_kit::test]
fn the_close_button_closes_the_bar(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.page(PAGE);
    app.keys("cmd-f");
    app.input("bold");
    assert!(app.open());
    let mut visual = gpui_kit::VisualTestContext::from_window(app.window, app.cx);
    let close = visual.debug_bounds("find-close").expect("the ✕ is drawn");
    visual.simulate_click(close.center(), gpui_kit::Modifiers::none());
    app.wait();
    assert!(!app.open() && app.page_focused(), "closed, the page has the caret");
    let at = nth(&app.body(), "bold", 0);
    assert_eq!(app.selection(), at..at + 4, "the current match selected, as Esc leaves it");
}
