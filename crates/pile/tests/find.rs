//! The find bar through a real (headless) window and the real key bindings (`e7/modes-find.md` §3.10 #18–#23):
//! ⌘F seeds from the selection; Enter, ⇧Enter, ⌘G and ⇧⌘G cycle and wrap; ⌥⌘F shows the replace field, ⌥⌘Enter
//! replaces every match in one undo step; Esc closes and the page has the caret on the match; ⌘E then ⌘G with the
//! bar closed; the find pasteboard both ways; Vim's `/bold text` finds `**bold** text`; private mode counts the
//! real text; Help → Keyboard Shortcuts lists Edit → Find's keys.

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
