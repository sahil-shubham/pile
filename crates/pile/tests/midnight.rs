//! A new day: the main window, left on today's page, moves to the new day's page by itself once
//! the day changes, at the first minute-long pause in typing, so writing that runs past midnight
//! stays on the page it was begun on. Back after hours away into a new day (the Mac asleep, pile
//! behind another app), a day page gives way to today's page before the first key lands; a note
//! he chose stays, with "Today →" in the title bar (`docs/PLAN-v0-core-flows.md` §5).
//!
//! The wall clock is pile's clock seam (`pile_core::time::set_now`); the minute checks and the
//! pause run on the test executor's clock, which, like the Mac's timers, stands still while the
//! Mac sleeps.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Modifiers, Pixels, TestAppContext,
    VisualTestContext,
};
use jiff::Zoned;
use jiff::civil::{Date, date};
use pile::pad::{Pad, Shown};
use pile_core::time::set_now;
use pile_core::{Page, PileDir};

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> App<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    let (window, pad) = (main.window, main.pad);
    cx.run_until_parked();
    let mut app = App { cx, window, pad };
    app.front();
    app
}

impl App<'_> {
    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(90);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(90);
    }

    /// The window in front, as when Sahil comes back to it.
    fn front(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.wait(16);
    }

    /// Another app in front of pile.
    fn behind(&mut self) {
        VisualTestContext::from_window(self.window, self.cx).deactivate_window();
        self.wait(16);
    }

    /// The Mac asleep until `time`: the wall clock moves on, its timers don't.
    fn sleep_until(&mut self, time: &str) {
        set_now(Some(at(time)));
    }

    /// pile behind another app until `time`, the Mac awake: the minute checks run all along.
    fn away_until(&mut self, time: &str, minutes: u64) {
        self.behind();
        set_now(Some(at(time)));
        for _ in 0..minutes {
            self.wait(60_000);
        }
    }

    /// Opens `path` as Finder or `pile path` would, the caret to its end to write on.
    fn open(&mut self, path: &Path) {
        self.cx.update(|cx| pile::windows::open(path, None, cx));
        self.wait(16);
        self.keys("cmd-down");
    }

    /// Where "Today →" is drawn in the title bar, if it is.
    fn today_cue(&mut self) -> Option<Bounds<Pixels>> {
        self.wait(16);
        VisualTestContext::from_window(self.window, self.cx).debug_bounds("today-cue")
    }

    fn click_today_cue(&mut self) {
        let at = self.today_cue().expect("Today → is drawn").center();
        VisualTestContext::from_window(self.window, self.cx).simulate_click(at, Modifiers::none());
        self.wait(16);
    }
}

fn at(time: &str) -> Zoned {
    time.parse().unwrap()
}

fn pile() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    // Canonical, as `windows::open` makes the paths it's given.
    let pile = PileDir::new(dir.path().canonicalize().unwrap(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    (dir, pile)
}

fn page(body: &str) -> String {
    format!("---\nid: 01JA0000000000000000000000\ncreated: 2026-10-19T09:00:00+02:00\n---\n{body}")
}

fn file_body(path: &Path) -> String {
    Page::parse(&std::fs::read_to_string(path).unwrap()).body().to_owned()
}

fn day_body(pile: &PileDir, day: Date) -> String {
    let text = std::fs::read_to_string(pile.day_page(day)).unwrap();
    Page::parse(&text).body().to_owned()
}

#[gpui_kit::test]
fn a_page_left_open_moves_to_the_new_day_a_minute_after_midnight(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (yesterday, today) = (date(2026, 10, 20), date(2026, 10, 21));
    set_now(Some(at("2026-10-20T23:58:30[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.type_text("Late thought.");
    assert_eq!(app.shown(), Some(Shown::Day(yesterday)));

    // Still the same day: nothing moves however long the page is left.
    app.wait(60_000);
    assert_eq!(app.shown(), Some(Shown::Day(yesterday)));

    set_now(Some(at("2026-10-21T00:00:10[Europe/Berlin]")));
    app.wait(60_000);
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.body(), "");
    assert_eq!(app.notice().as_deref(), Some("A new day"));
    assert_eq!(day_body(&pile, yesterday), "Late thought.");
    assert!(
        !pile.day_page(today).exists(),
        "the new day's page is written on its first keystroke"
    );
}

#[gpui_kit::test]
fn writing_across_midnight_stays_on_its_page_until_a_pause(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (yesterday, today) = (date(2026, 10, 20), date(2026, 10, 21));
    set_now(Some(at("2026-10-20T23:59:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.type_text("Writing past");
    set_now(Some(at("2026-10-21T00:00:05[Europe/Berlin]")));

    // Three minutes of writing, a word every ten seconds: every check finds typing.
    let words = [" midnight", ",", " and", " on", " and", " on"].repeat(3);
    for word in &words {
        app.type_text(word);
        app.wait(10_000);
        assert_eq!(app.shown(), Some(Shown::Day(yesterday)), "mid-sentence");
    }
    let written = format!("Writing past{}", words.concat());
    assert_eq!(app.body(), written);

    // The first minute without typing, and the window is on the new day, saying so (for a few
    // seconds: it's a notice that something was done).
    for _ in 0..120 {
        if app.shown() == Some(Shown::Day(today)) {
            break;
        }
        app.wait(1_000);
    }
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.notice().as_deref(), Some("A new day"));
    assert_eq!(day_body(&pile, yesterday), written);
}

// (a) The window left on the day's page overnight, the Mac asleep with pile in front: no window
// comes forward in the morning, and the first key could land before the minute check runs.
#[gpui_kit::test]
fn the_first_key_after_a_night_asleep_is_written_on_the_new_days_page(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (yesterday, today) = (date(2026, 10, 20), date(2026, 10, 21));
    set_now(Some(at("2026-10-20T23:40:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.type_text("Evening.");
    app.sleep_until("2026-10-21T07:45:00[Europe/Berlin]");
    assert_eq!(app.shown(), Some(Shown::Day(yesterday)), "still asleep");

    app.type_text("Morning.");
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.body(), "Morning.");
    app.wait(500);
    assert_eq!(day_body(&pile, today), "Morning.");
    assert_eq!(day_body(&pile, yesterday), "Evening.");
    assert_eq!(app.notice().as_deref(), Some("A new day"));
}

// (a) With Vim keys, left in Insert mode: the morning's first word is typed whole on the new page,
// not taken as Normal-mode commands there.
#[gpui_kit::test]
fn in_vims_insert_mode_the_mornings_first_word_is_typed_whole(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (yesterday, today) = (date(2026, 10, 20), date(2026, 10, 21));
    set_now(Some(at("2026-10-20T23:40:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.cx.update(|cx| cx.set_global(pile::VimKeys(true)));
    app.wait(16);
    app.keys("i");
    app.type_text("Evening.");
    app.sleep_until("2026-10-21T07:45:00[Europe/Berlin]");
    app.type_text("Morning.");
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.body(), "Morning.");
    assert_eq!(day_body(&pile, yesterday), "Evening.");
    let mode = app.cx.update(|cx| app.pad.read(cx).vim_mode());
    assert_eq!(mode, Some(pile_vim::Mode::Insert));
}

// (a) The same night with pile behind another app: bringing it forward brings today.
#[gpui_kit::test]
fn a_day_page_left_behind_overnight_comes_forward_on_today(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let today = date(2026, 10, 21);
    set_now(Some(at("2026-10-20T22:10:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.type_text("Evening.");
    app.behind();
    app.sleep_until("2026-10-21T08:05:00[Europe/Berlin]");
    app.front();
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.body(), "");
}

// (b) Launched the next morning: today's page, whatever the main window showed when pile quit.
#[gpui_kit::test]
fn a_launch_the_next_morning_opens_on_today(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let stem = pile.days().join("2026-10-20.late.md");
    std::fs::write(&stem, page("Night notes.\n")).unwrap();
    let remembered = serde_json::json!({
        "windows": { pile.root().to_str().unwrap(): { "last": stem } }
    });
    std::fs::write(
        pile.private().join("windows.json"),
        serde_json::to_vec(&remembered).unwrap(),
    )
    .unwrap();
    set_now(Some(at("2026-10-21T08:05:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    assert_eq!(app.shown(), Some(Shown::Day(date(2026, 10, 21))));
    assert!(app.today_cue().is_none());
}

// (b) Started by opening today's page (Finder, `pile path`): it's today's page, and follows the
// day as one opened any other way does.
#[gpui_kit::test]
fn todays_page_opened_at_launch_follows_the_day(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (yesterday, today) = (date(2026, 10, 20), date(2026, 10, 21));
    set_now(Some(at("2026-10-20T23:58:00[Europe/Berlin]")));
    std::fs::write(pile.day_page(yesterday), page("Earlier.\n")).unwrap();
    cx.update(pile::init);
    let path = pile.day_page(yesterday);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open(&path, None, cx);
        pile::windows::main_window(cx).expect("the main window")
    });
    cx.run_until_parked();
    let mut app = App {
        cx,
        window: main.window,
        pad: main.pad,
    };
    app.front();
    assert_eq!(app.shown(), Some(Shown::Day(yesterday)));
    set_now(Some(at("2026-10-21T00:00:30[Europe/Berlin]")));
    app.wait(120_000);
    assert_eq!(app.shown(), Some(Shown::Day(today)));
}

// (c) Writing in a stem across midnight: it's his note, nothing moves or appears.
#[gpui_kit::test]
fn writing_in_a_stem_across_midnight_is_never_interrupted(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let stem = pile.days().join("2026-10-20.late.md");
    std::fs::write(&stem, page("Begun.\n")).unwrap();
    set_now(Some(at("2026-10-20T23:58:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.open(&stem);
    app.type_text("Past");
    set_now(Some(at("2026-10-21T00:00:05[Europe/Berlin]")));
    let words = [" midnight", ",", " and", " on"].repeat(3);
    for word in &words {
        app.type_text(word);
        app.wait(10_000);
        assert_eq!(app.shown(), Some(Shown::File(stem.clone())), "mid-sentence");
    }
    // A long pause to think: still his note, nothing in the title bar.
    set_now(Some(at("2026-10-21T00:09:00[Europe/Berlin]")));
    app.wait(5 * 60_000);
    assert_eq!(app.shown(), Some(Shown::File(stem.clone())));
    assert!(app.today_cue().is_none());
    assert_eq!(app.notice(), None);
    assert_eq!(file_body(&stem), format!("Begun.\nPast{}", words.concat()));
}

// (c) The stem left open overnight: in the morning it's still there, his to go on with, and the
// title bar says today is a click away.
#[gpui_kit::test]
fn a_note_left_open_overnight_stays_with_today_a_click_away(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let today = date(2026, 10, 21);
    let stem = pile.days().join("2026-10-20.late.md");
    std::fs::write(&stem, page("Begun.\n")).unwrap();
    set_now(Some(at("2026-10-20T23:30:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.open(&stem);
    assert!(app.today_cue().is_none());
    app.behind();
    app.sleep_until("2026-10-21T08:05:00[Europe/Berlin]");
    app.front();
    assert_eq!(app.shown(), Some(Shown::File(stem.clone())));
    assert!(app.today_cue().is_some(), "Today → in the title bar");
    // Writing goes on in the note.
    app.type_text("More.");
    assert_eq!(app.shown(), Some(Shown::File(stem.clone())));
    app.wait(500);
    assert_eq!(file_body(&stem), "Begun.\nMore.");
    app.click_today_cue();
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert!(app.today_cue().is_none());
}

// (c) Asleep with the note in front, the first key next morning: it goes in the note, and the
// cue appears.
#[gpui_kit::test]
fn the_first_key_of_the_morning_in_a_note_stays_in_it(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let stem = pile.days().join("2026-10-20.late.md");
    std::fs::write(&stem, page("Begun.\n")).unwrap();
    set_now(Some(at("2026-10-20T23:30:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.open(&stem);
    app.sleep_until("2026-10-21T08:05:00[Europe/Berlin]");
    app.type_text("More.");
    assert_eq!(app.shown(), Some(Shown::File(stem.clone())));
    app.wait(500);
    assert_eq!(file_body(&stem), "Begun.\nMore.");
    assert!(app.today_cue().is_some());
}

// (d) Stepped back to an earlier day in the evening; the next morning that day gives way to today
// (it's a step back, ⌘[).
#[gpui_kit::test]
fn a_day_stepped_back_to_gives_way_to_today_the_next_morning(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let (before, today) = (date(2026, 10, 19), date(2026, 10, 21));
    std::fs::write(pile.day_page(before), page("Monday.\n")).unwrap();
    set_now(Some(at("2026-10-20T21:00:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.keys("alt-cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(before)));
    app.behind();
    app.sleep_until("2026-10-21T07:30:00[Europe/Berlin]");
    app.front();
    assert_eq!(app.shown(), Some(Shown::Day(today)));
    assert_eq!(app.notice().as_deref(), Some("A new day"));
    app.keys("cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(before)));
}

// (d) The same, with the Mac awake all night and pile behind: the minute check brings today
// before he's back.
#[gpui_kit::test]
fn a_day_stepped_back_to_gives_way_to_today_overnight_with_the_mac_awake(
    cx: &mut TestAppContext,
) {
    let (_dir, pile) = pile();
    let (before, today) = (date(2026, 10, 19), date(2026, 10, 21));
    std::fs::write(pile.day_page(before), page("Monday.\n")).unwrap();
    set_now(Some(at("2026-10-20T21:00:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.keys("alt-cmd-[");
    app.away_until("2026-10-21T06:00:00[Europe/Berlin]", 2);
    assert_eq!(app.shown(), Some(Shown::Day(today)));
}

// (d) What he chose holds through a short break across midnight, and through a long one in the
// same day.
#[gpui_kit::test]
fn a_day_stepped_back_to_stays_through_a_break_without_a_night(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let before = date(2026, 10, 19);
    std::fs::write(pile.day_page(before), page("Monday.\n")).unwrap();
    set_now(Some(at("2026-10-20T23:50:00[Europe/Berlin]")));
    let mut app = launch(cx, &pile);
    app.keys("alt-cmd-[");
    app.away_until("2026-10-21T00:35:00[Europe/Berlin]", 3);
    app.front();
    assert_eq!(app.shown(), Some(Shown::Day(before)), "45 minutes away");

    app.away_until("2026-10-21T19:00:00[Europe/Berlin]", 3);
    app.front();
    assert_eq!(app.shown(), Some(Shown::Day(before)), "the same day");
    assert!(app.today_cue().is_none());
}
