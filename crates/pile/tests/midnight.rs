//! Midnight: the main window, left on today's page, moves to the new day's page by itself once
//! the day changes, at the first minute-long pause in typing, so writing that runs past midnight
//! stays on the page it was begun on.
//!
//! The wall clock is pile's clock seam (`pile_core::time::set_now`); the minute checks and the
//! pause run on the test executor's clock.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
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
    App { cx, window, pad }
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
}

fn at(time: &str) -> Zoned {
    time.parse().unwrap()
}

fn pile() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    (dir, pile)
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
