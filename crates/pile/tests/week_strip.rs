//! The week strip on a day page (look.md §20): the title bar shows the day's week, a dot under
//! each day per note it has, the open day in a chip; clicking a day opens it, stepping days moves
//! the chip, and the strip brightens under the pointer. Through the real window, its key bindings
//! and a pile in a temporary folder, on Thursday 29 October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Hsla, Modifiers, TestAppContext,
    VisualTestContext, point,
};
use jiff::civil::{Date, date};
use pile::pad::{Pad, Shown};
use pile::style::Style;
use pile_core::PileDir;
use pile_core::time::set_now;

const TODAY: Date = date(2026, 10, 29);

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

/// The week of 26 October to 1 November: Tuesday's page, Wednesday's page and a stem, Friday's
/// page and four stems, a stem alone on Saturday, and an older day page the week before.
fn launch<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> App<'a> {
    set_now(Some("2026-10-29T10:00[Asia/Kolkata]".parse().unwrap()));
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    for name in [
        "2026-10-23.md",
        "2026-10-27.md",
        "2026-10-28.md",
        "2026-10-28.work.md",
        "2026-10-30.md",
        "2026-10-30.work.md",
        "2026-10-30.reading.md",
        "2026-10-30.trip.md",
        "2026-10-30.trip.packing.md",
        "2026-10-31.call.md",
        // Not notes of a day.
        "2026-10-26.png",
        "groceries.md",
    ] {
        std::fs::write(pile.days().join(name), "Some words.\n").unwrap();
    }
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn settle(&mut self) {
        self.wait(50);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.settle();
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.settle();
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn visual(&mut self) -> VisualTestContext {
        VisualTestContext::from_window(self.window, self.cx)
    }

    /// Where `day`'s label is drawn in the title bar, if it is.
    fn day(&mut self, day: Date) -> Option<Bounds<gpui_kit::Pixels>> {
        let selector: &'static str = format!("week-day-{day}").leak();
        self.visual().debug_bounds(selector)
    }

    /// The days of the week drawn, Monday first.
    fn week(&mut self) -> Vec<Date> {
        let monday = self.shown_monday();
        (0..7)
            .map(|i| monday.checked_add(jiff::Span::new().days(i)).unwrap())
            .filter(|d| self.day(*d).is_some())
            .collect()
    }

    fn shown_monday(&mut self) -> Date {
        let Some(Shown::Day(open)) = self.shown() else {
            panic!("a day page is shown");
        };
        let back = i64::from(open.weekday().to_monday_zero_offset());
        open.checked_sub(jiff::Span::new().days(back)).unwrap()
    }

    /// The quads painted in the last frame, in logical pixels, with their colour.
    fn quads(&mut self) -> Vec<(Bounds<f32>, Hsla)> {
        self.cx
            .update_window(self.window, |_, window, _| {
                let scale = window.scale_factor();
                window
                    .painted_quads()
                    .into_iter()
                    .filter_map(|q| {
                        let colour = q.background.as_solid()?;
                        let b = q.bounds;
                        Some((
                            Bounds {
                                origin: point(
                                    b.origin.x.as_f32() / scale,
                                    b.origin.y.as_f32() / scale,
                                ),
                                size: gpui_kit::size(
                                    b.size.width.as_f32() / scale,
                                    b.size.height.as_f32() / scale,
                                ),
                            },
                            colour,
                        ))
                    })
                    .collect()
            })
            .unwrap()
    }

    /// The dots drawn under `day`, and their colours.
    fn dots(&mut self, day: Date) -> Vec<Hsla> {
        let at = self
            .day(day)
            .unwrap_or_else(|| panic!("{day} is in the strip"));
        self.quads()
            .into_iter()
            .filter(|(b, _)| b.size.width <= 4. && b.size.height <= 4. && b.size.width > 0.)
            .filter(|(b, _)| inside(b, at))
            .map(|(_, colour)| colour)
            .collect()
    }

    fn dot_counts(&mut self) -> Vec<usize> {
        self.week()
            .into_iter()
            .map(|d| self.dots(d).len())
            .collect()
    }

    /// The day whose label sits in the open day's chip.
    fn chip(&mut self) -> Vec<Date> {
        let tint = self
            .cx
            .update(|cx| Style::get(cx).palette.faint.opacity(0.22));
        let chips: Vec<Bounds<f32>> = self
            .quads()
            .into_iter()
            .filter(|(_, colour)| *colour == tint)
            .map(|(b, _)| b)
            .collect();
        self.week()
            .into_iter()
            .filter(|d| {
                let at = self.day(*d).unwrap();
                chips.iter().any(|c| same(c, at))
            })
            .collect()
    }

    fn click(&mut self, day: Date) {
        let at = self.day(day).unwrap();
        self.visual().simulate_click(at.center(), Modifiers::none());
        self.settle();
    }

    fn hover(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
        self.visual()
            .simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
    }
}

fn inside(b: &Bounds<f32>, at: Bounds<gpui_kit::Pixels>) -> bool {
    let (left, top) = (f32::from(at.left()), f32::from(at.top()));
    let (right, bottom) = (f32::from(at.right()), f32::from(at.bottom()));
    b.origin.x >= left
        && b.origin.y >= top
        && b.origin.x + b.size.width <= right
        && b.origin.y + b.size.height <= bottom
}

fn same(b: &Bounds<f32>, at: Bounds<gpui_kit::Pixels>) -> bool {
    (b.origin.x - f32::from(at.left())).abs() < 0.5
        && (b.origin.y - f32::from(at.top())).abs() < 0.5
        && (b.size.width - f32::from(at.size.width)).abs() < 0.5
}

fn d(day: i8) -> Date {
    if day < 20 {
        date(2026, 11, day)
    } else {
        date(2026, 10, day)
    }
}

#[gpui_kit::test]
fn a_day_shows_its_week_with_a_dot_per_note(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert_eq!(app.shown(), Some(Shown::Day(TODAY)));
    assert_eq!(
        app.week(),
        [d(26), d(27), d(28), d(29), d(30), d(31), d(1)],
        "Monday to Sunday"
    );
    // Nothing; a page; a page and a stem; today, not written in yet; a page and four stems,
    // shown as the most dots there are; a stem alone; nothing.
    assert_eq!(app.dot_counts(), [0, 1, 2, 0, 4, 1, 0]);

    // Today's first words make its page: a dot at once.
    app.input("Morning.");
    assert_eq!(app.dot_counts(), [0, 1, 2, 1, 4, 1, 0]);
    // Once saved, its file is the same note, not another.
    app.wait(500);
    assert!(app.pile.day_page(TODAY).exists());
    assert_eq!(app.dot_counts(), [0, 1, 2, 1, 4, 1, 0]);

    // A stem made from today: another.
    app.input(" [[.work");
    app.keys("enter");
    assert!(app.pile.days().join("2026-10-29.work.md").exists());
    assert_eq!(app.dot_counts(), [0, 1, 2, 2, 4, 1, 0]);

    // A note made elsewhere shows once the window is back in front.
    std::fs::write(
        app.pile.days().join("2026-10-26.md"),
        "Written in another app.\n",
    )
    .unwrap();
    app.visual().deactivate_window();
    app.settle();
    app.cx
        .update_window(app.window, |_, window, _| window.activate_window())
        .unwrap();
    app.settle();
    assert_eq!(app.dot_counts(), [1, 1, 2, 2, 4, 1, 0]);
    set_now(None);
}

#[gpui_kit::test]
fn clicking_a_day_opens_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert_eq!(app.chip(), [TODAY]);
    app.click(d(27));
    assert_eq!(app.shown(), Some(Shown::Day(d(27))));
    assert_eq!(app.chip(), [d(27)], "the chip moves to the day opened");
    assert_eq!(app.week().len(), 7, "the same week");
    // A day with nothing in it opens too, empty, and isn't made until it's written in.
    app.click(d(1));
    assert_eq!(app.shown(), Some(Shown::Day(d(1))));
    assert_eq!(app.chip(), [d(1)]);
    assert!(!app.pile.day_page(d(1)).exists());
    // Back (⌘[) returns to the day before, as after any page change.
    app.keys("cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(d(27))));
    set_now(None);
}

#[gpui_kit::test]
fn stepping_days_moves_the_chip_and_today_keeps_its_mark(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("Today.");
    let accent = app.cx.update(|cx| Style::get(cx).palette.accent);
    let today_dot = app.dots(TODAY);
    assert_eq!(today_dot.len(), 1);
    assert_eq!(today_dot[0].h, accent.h, "today's mark is the accent");

    app.keys("alt-cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(d(28))));
    assert_eq!(app.chip(), [d(28)]);
    assert_eq!(
        app.dots(TODAY),
        today_dot,
        "today stays marked while another day is open"
    );

    app.keys("alt-cmd-[");
    assert_eq!(app.chip(), [d(27)]);
    // Past the week's first page: the week before, its own Monday to Sunday.
    app.keys("alt-cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(date(2026, 10, 23))));
    assert_eq!(app.week().first(), Some(&date(2026, 10, 19)));
    assert_eq!(app.chip(), [date(2026, 10, 23)]);
    assert!(app.day(TODAY).is_none(), "today's week isn't drawn");

    app.keys("alt-cmd-]");
    assert_eq!(app.chip(), [d(27)]);
    set_now(None);
}

#[gpui_kit::test]
fn the_strip_is_dim_until_the_pointer_is_over_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let (muted, ink) = app.cx.update(|cx| {
        let p = Style::get(cx).palette;
        (p.muted, p.ink)
    });
    let page = app
        .cx
        .update(|cx| app.pad.read(cx).view_bounds(cx).center());
    app.hover(page);
    assert_eq!(
        app.dots(d(30)),
        [muted; 4],
        "dim while the pointer is on the page"
    );

    let over = app.day(d(28)).unwrap().center();
    app.hover(over);
    assert_eq!(app.dots(d(30)), [ink; 4], "the whole week at full strength");
    assert_eq!(app.dots(d(28)), [ink; 2]);

    app.hover(page);
    assert_eq!(app.dots(d(30)), [muted; 4], "dim again");
    set_now(None);
}

#[gpui_kit::test]
fn a_page_other_than_a_day_keeps_its_title(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let note = app.pile.root().join("notes/Reading.md");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    std::fs::write(&note, "Books.\n").unwrap();
    let opened = note.clone();
    app.cx.update(|cx| pile::windows::open(&opened, None, cx));
    app.settle();
    assert_eq!(app.shown(), Some(Shown::File(note)));
    assert!(app.visual().debug_bounds("week").is_none(), "no strip");
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).title()), "Reading.md");
    // A stem of a day opened as a note is no day page either.
    let stem = app.pile.days().join("2026-10-28.work.md");
    app.cx.update(|cx| pile::windows::open(&stem, None, cx));
    app.settle();
    assert!(app.visual().debug_bounds("week").is_none());
    set_now(None);
}

#[gpui_kit::test]
fn the_iphone_keeps_the_date(cx: &mut TestAppContext) {
    // Seven days don't fit the phone's top bar at a finger's size (look.md §20).
    cx.update(pile::touch::enable);
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert_eq!(app.shown(), Some(Shown::Day(TODAY)));
    assert!(app.visual().debug_bounds("week").is_none(), "no strip");
    assert_eq!(
        app.cx.update(|cx| app.pad.read(cx).title()),
        "Thursday, 29 October 2026"
    );
    set_now(None);
}
