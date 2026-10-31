//! A stranger's first run, as `docs/research/onboarding.md` walked it: a new pile opens on a
//! welcome that goes at the first key and never comes back once something is written; an empty
//! day page shows a quiet hint until each key it names has been used; Private Mode and the line's
//! age say what they are the first time they show. Through the real bindings in a real window,
//! with relaunches that read what was kept.

use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext,
};
use pile::pad::Pad;
use pile::settings::Settings;
use pile::welcome::{self, Intro};
use pile_core::PileDir;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
    _dir: tempfile::TempDir,
}

/// A pile in a new folder; `pages` are written into it first, as `(path, text)`.
fn launch<'a>(cx: &'a mut TestAppContext, pages: &[(&str, &str)]) -> App<'a> {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    for (rel, text) in pages {
        let path = pile.root().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    cx.update(pile::init);
    let (window, pad) = open(cx, &pile);
    App {
        cx,
        window,
        pad,
        pile,
        _dir: dir,
    }
}

fn open(cx: &mut TestAppContext, pile: &PileDir) -> (AnyWindowHandle, Entity<Pad>) {
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    cx.update(pile::set_menus);
    (main.window, main.pad)
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(16);
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(16);
    }

    /// pile quits (the window closes, its page saved and let go) and starts again on the same
    /// pile.
    fn relaunch(&mut self) {
        self.wait(1_000);
        self.cx.dispatch_action(self.window, pile::CloseWindow);
        self.cx.run_until_parked();
        (self.window, self.pad) = open(self.cx, &self.pile);
    }

    fn intro(&mut self) -> Option<Intro> {
        self.cx.update(|cx| self.pad.read(cx).intro())
    }

    /// What the intro says, line by line.
    fn says(&mut self) -> Vec<String> {
        let intro = self.intro().expect("an intro is shown");
        self.cx
            .update(|cx| welcome::intro_text(intro, &self.pile, cx))
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn settings(&self) -> Settings {
        Settings::load(&self.pile)
    }

    fn come_forward(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.wait(16);
    }

    fn frame(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn drawn(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.frame();
        VisualTestContext::from_window(self.window, self.cx).debug_bounds(selector)
    }

    fn click(&mut self, selector: &'static str) {
        let at = self
            .drawn(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        VisualTestContext::from_window(self.window, self.cx).simulate_click(at, Modifiers::none());
        self.wait(16);
    }

    /// The caret's line's age as drawn this frame.
    fn age(&mut self) -> Option<String> {
        self.frame();
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| pad.read(cx).line_age_label(window, cx))
            .unwrap()
    }
}

#[gpui_kit::test]
fn a_new_pile_opens_on_the_welcome_which_never_comes_back_once_written(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[]);
    assert_eq!(app.intro(), Some(Intro::Welcome));
    let says = app.says();
    let root = app.pile.root().display().to_string();
    assert_eq!(says[0], "Welcome to pile");
    assert!(
        says.iter().any(|l| l.contains(&root) && l.ends_with("Show in Finder")),
        "it says where the pages are: {says:?}"
    );
    for key in ["⌘P", "⌘⇧L", "⌘L"] {
        assert!(says.iter().any(|l| l.starts_with(key)), "{key} in {says:?}");
    }
    assert!(says.iter().any(|l| l.contains("Vim keys")), "{says:?}");
    assert!(app.drawn("welcome").is_some(), "drawn under the first line");

    // Leaving without writing: it's there again next time.
    app.relaunch();
    assert_eq!(app.intro(), Some(Intro::Welcome));

    app.input("F");
    assert_eq!(app.intro(), None, "the first key takes it away");
    assert!(app.drawn("welcome").is_none());
    assert!(app.settings().editor.welcomed);

    // Even with the page emptied again, it doesn't come back: the hint does instead.
    app.keys("backspace");
    app.relaunch();
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).body(cx)), "");
    assert_eq!(app.intro(), Some(Intro::EmptyDay));
}

#[gpui_kit::test]
fn a_pile_with_writing_in_it_gets_the_hint_not_the_welcome(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[("notes/ideas.md", "Written before pile.\n")]);
    assert_eq!(app.intro(), Some(Intro::EmptyDay));
    assert!(app.drawn("empty-day-hint").is_some());
}

#[gpui_kit::test]
fn the_vim_switch_on_the_welcome_turns_vim_keys_on(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[]);
    app.click("welcome-vim");
    assert!(app.cx.update(|cx| pile::vim_keys(cx)));
    assert!(app.settings().editor.vim, "kept");
    assert_eq!(app.intro(), Some(Intro::Welcome), "nothing was written");
}

#[gpui_kit::test]
fn the_empty_day_hint_drops_each_key_once_used_and_then_goes(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[("days/2026-10-01.md", "A day before.\n")]);
    let days = app.pile.days().display().to_string();
    let says = app.says();
    assert_eq!(says[0], format!("Today's page, saved as you write, in {days}."));
    assert_eq!(says[1], "⌘P another page · ⌘⇧L the sidebar · ⌘L ask about a line");

    app.keys("cmd-p");
    app.keys("escape");
    assert_eq!(app.says()[1], "⌘⇧L the sidebar · ⌘L ask about a line");
    app.relaunch();
    assert_eq!(app.says()[1], "⌘⇧L the sidebar · ⌘L ask about a line", "kept");

    app.keys("cmd-shift-l");
    app.keys("cmd-shift-l");
    assert_eq!(app.says()[1], "⌘L ask about a line");
    app.keys("cmd-l");
    app.keys("escape");
    app.relaunch();
    assert_eq!(app.intro(), None, "every key used: no hint");
}

#[gpui_kit::test]
fn private_mode_says_what_it_does_the_first_time(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[("days/2026-10-01.md", "A day before.\n")]);
    app.input("Some words.");
    app.keys("ctrl-cmd-p");
    let said = app.notice().expect("the first time, a notice");
    assert!(said.starts_with("Private Mode:") && said.contains("⌃⌘P"), "{said}");
    assert!(app.settings().editor.private_explained);
    app.wait(5_000);
    assert_eq!(app.notice(), None, "it goes after a few seconds");
    app.keys("ctrl-cmd-p");
    app.keys("ctrl-cmd-p");
    assert_eq!(app.notice(), None, "the second time it says nothing");
}

/// The line's age ("You, just now") read like a collaborator's mark (`onboarding.md` §1.2 row 2).
/// The first pause it shows in, it says what it is beside itself; from the next, only the age,
/// for good. Nothing goes up under the title bar for it.
#[gpui_kit::test]
fn the_lines_age_says_what_it_is_the_first_time_it_shows(cx: &mut TestAppContext) {
    let mut app = launch(cx, &[("days/2026-10-01.md", "A day before.\n")]);
    app.come_forward();
    app.input("A line to come back to.");
    assert_eq!(app.age(), None, "nothing while typing");
    app.wait(1_500);
    let explained = format!("You, just now — {}", welcome::LINE_AGE);
    assert_eq!(app.age().as_deref(), Some(explained.as_str()), "the first pause");
    app.wait(1_000);
    assert_eq!(app.age().as_deref(), Some(explained.as_str()), "through that pause");
    assert_eq!(app.notice(), None);

    app.input(" More.");
    app.wait(1_500);
    assert_eq!(app.age().as_deref(), Some("You, just now"), "the next pause: the age alone");
    assert!(app.settings().editor.line_age_explained);

    app.relaunch();
    app.come_forward();
    app.keys("end");
    app.wait(1_500);
    assert_eq!(app.age().as_deref(), Some("You, just now"), "and after a relaunch");
}
