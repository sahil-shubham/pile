//! The week strip on a day page or stem (look.md §20): the title bar shows the day's week, its
//! labels on the window buttons' line and a dot under each day per note it has, the open note's
//! day in a chip and its dot lit; clicking a day opens it, stepping days moves the chip, and the
//! strip fades up under the pointer and back.
//! Through the real window, its key bindings and a pile in a temporary folder, on Thursday 29
//! October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Hsla, Modifiers, TestAppContext,
    VisualTestContext, point, px, size,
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

    /// Where `day`'s label's line is drawn, without its dots: the top of its day's box, past the
    /// 1.5 pt over the label, for the label's 15 pt line (`pad/week.rs`: `ABOVE`, `LABEL_LINE`).
    /// The label has no box of its own to find: one would cost every frame.
    fn label(&mut self, day: Date) -> Bounds<gpui_kit::Pixels> {
        let at = self
            .day(day)
            .unwrap_or_else(|| panic!("{day} is in the strip"));
        Bounds {
            origin: point(at.origin.x, at.origin.y + px(1.5)),
            size: size(at.size.width, px(15.)),
        }
    }

    /// How far each day's label's line is off the window buttons' line, Monday first.
    fn labels_off_line(&mut self) -> Vec<f32> {
        // AppKit's window buttons are 14 pt circles, from `Space::window_buttons`.
        let line = self
            .cx
            .update(|cx| f32::from(Style::get(cx).space.window_buttons.y) + 7.);
        self.week()
            .into_iter()
            .map(|d| f32::from(self.label(d).center().y) - line)
            .collect()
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
        let open = match self.shown() {
            Some(Shown::Day(open)) => open,
            // A stem: `days/2026-10-29.work.md`.
            Some(Shown::File(path)) => path.file_name().unwrap().to_str().unwrap()[..10]
                .parse()
                .unwrap(),
            None => panic!("a note is shown"),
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

    /// The dots in the accent, by day and place: the open note's.
    fn lit(&mut self) -> Vec<(Date, usize)> {
        let accent = self.cx.update(|cx| Style::get(cx).palette.accent);
        let mut lit = Vec::new();
        for day in self.week() {
            for (i, dot) in self.dots(day).into_iter().enumerate() {
                if (dot.h - accent.h).abs() < 0.01 && dot.s > 0.3 {
                    lit.push((day, i));
                }
            }
        }
        lit
    }

    /// Opens `name` in `days/`, as Finder or ⌘P would: in the main window, in place.
    fn open_note(&mut self, name: &str) {
        let path = self.pile.days().join(name);
        self.cx.update(|cx| pile::windows::open(&path, None, cx));
        self.settle();
        assert_eq!(self.shown(), Some(Shown::File(path)));
    }

    /// Moves the pointer to `at`, without letting any time pass.
    fn pointer(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
        self.visual()
            .simulate_mouse_move(at, None, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Lets `ms` pass a frame (16 ms) at a time, drawing each frame asked for.
    fn frames(&mut self, ms: u64) {
        let mut left = ms;
        while left > 0 {
            let step = left.min(16);
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(step));
            self.next_frame();
            left -= step;
        }
    }

    /// Whether nothing asks for frame after frame: once what's pending is drawn (a redraw also
    /// leaves the input method's place to update on the next frame), no more is asked for.
    fn still(&mut self) -> bool {
        self.next_frame();
        self.next_frame() == 0
    }

    /// Draws the next frame if one was asked for; how many things asked.
    fn next_frame(&mut self) -> usize {
        let asked = self
            .cx
            .update_window(self.window, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
        asked
    }
}

/// Whether `c` lies strictly between `a` and `b`, channel by channel.
fn between(c: Hsla, a: Hsla, b: Hsla) -> bool {
    let (c, a, b) = (c.to_rgb(), a.to_rgb(), b.to_rgb());
    [(c.r, a.r, b.r), (c.g, a.g, b.g), (c.b, a.b, b.b)]
        .into_iter()
        .all(|(c, a, b)| a.min(b) < c && c < a.max(b))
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
fn stepping_days_moves_the_chip_and_the_open_notes_dot(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("Today.");
    assert_eq!(app.lit(), [(TODAY, 0)], "today's page is the note open");

    app.keys("alt-cmd-[");
    assert_eq!(app.shown(), Some(Shown::Day(d(28))));
    assert_eq!(app.chip(), [d(28)]);
    assert_eq!(
        app.lit(),
        [(d(28), 0)],
        "today's dot goes back to the rest's colour"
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
fn each_dot_is_a_note_and_the_open_one_is_lit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // Today's page, once written in, then a stem of it: the page's dot is the open one.
    app.input("Morning. [[.work");
    app.keys("enter");
    assert_eq!(app.dots(TODAY).len(), 2);
    assert_eq!(app.lit(), [(TODAY, 0)]);

    // The stem open in the window: the same week, today's chip, its own dot lit, the page's not.
    app.open_note("2026-10-29.work.md");
    assert_eq!(app.week().len(), 7);
    assert_eq!(app.chip(), [TODAY]);
    assert_eq!(app.lit(), [(TODAY, 1)]);

    // Friday's page and its stems in order: page, reading, trip, trip.packing, work. The
    // second is the second dot; the fifth, past the four drawn, lights the fourth.
    app.open_note("2026-10-30.reading.md");
    assert_eq!(app.chip(), [d(30)]);
    assert_eq!(app.lit(), [(d(30), 1)]);
    app.open_note("2026-10-30.trip.packing.md");
    assert_eq!(app.lit(), [(d(30), 3)]);
    app.open_note("2026-10-30.work.md");
    assert_eq!(app.dots(d(30)).len(), 4);
    assert_eq!(app.lit(), [(d(30), 3)]);

    // A stem with no page that day: its one dot.
    app.open_note("2026-10-31.call.md");
    assert_eq!(app.lit(), [(d(31), 0)]);
    // Clicking its day opens the day's page, which has nothing yet: no dot is lit.
    app.click(d(31));
    assert_eq!(app.shown(), Some(Shown::Day(d(31))));
    assert_eq!(app.lit(), []);
    set_now(None);
}

#[gpui_kit::test]
fn the_strip_fades_up_under_the_pointer_and_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let (muted, ink) = app.cx.update(|cx| {
        let p = Style::get(cx).palette;
        (p.muted, p.ink)
    });
    let page = app
        .cx
        .update(|cx| app.pad.read(cx).view_bounds(cx).center());
    let over = app.day(d(28)).unwrap().center();
    app.pointer(page);
    assert_eq!(
        app.dots(d(30)),
        [muted; 4],
        "dim while the pointer is on the page"
    );
    assert!(app.still(), "at rest, nothing asks for frames");

    // Onto the strip: dim as it starts, between halfway, full once it's done.
    app.pointer(over);
    assert_eq!(app.dots(d(30)), [muted; 4]);
    app.frames(75);
    let half = app.dots(d(30))[0];
    assert!(
        between(half, muted, ink),
        "{half:?} between {muted:?} and {ink:?}"
    );
    assert!(!app.still(), "while it fades, each frame asks for the next");
    app.frames(100);
    assert_eq!(app.dots(d(30)), [ink; 4], "the whole week at full strength");
    assert_eq!(app.dots(d(28)), [ink, ink]);
    assert!(app.still(), "done: no more frames");

    // Off and straight back on: it turns from where it is, without a jump.
    app.pointer(page);
    app.frames(60);
    let going = app.dots(d(30))[0];
    assert!(between(going, muted, ink), "{going:?}");
    app.pointer(over);
    assert_eq!(app.dots(d(30))[0], going, "it carries on from there");
    app.frames(200);
    assert_eq!(app.dots(d(30)), [ink; 4]);

    // Off for good: dim again, and still.
    app.pointer(page);
    app.frames(250);
    assert_eq!(app.dots(d(30)), [muted; 4], "dim again");
    assert!(app.still());

    // Reduce Motion: no fade, straight to full.
    app.cx.update(|cx| cx.set_reduce_motion(true));
    app.pointer(over);
    assert_eq!(app.dots(d(30)), [ink; 4]);
    assert!(app.still());
    set_now(None);
}

/// A note that isn't a day's is titled by the name it was made with, without `.md`.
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
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).title()), "Reading");
    set_now(None);
}

/// A stem is named in the title bar: its day is the strip's chip and its own name follows the
/// strip on the labels' line ("› trip › packing" for a stem's stem); its title says both, for the
/// window's title and wherever the strip doesn't fit. A day's page has no name after the strip.
#[gpui_kit::test]
fn a_stem_is_named_after_the_strip(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.open_note("2026-10-30.trip.packing.md");
    assert_eq!(
        app.cx.update(|cx| app.pad.read(cx).title()),
        "Friday, 30 October 2026 › trip › packing"
    );
    assert_eq!(app.chip(), [d(30)]);
    let stem = app
        .visual()
        .debug_bounds("week-stem")
        .expect("the stem's name after the strip");
    let sunday = app.day(d(1)).unwrap();
    assert!(stem.origin.x >= sunday.right(), "after the week: {stem:?} {sunday:?}");
    assert!(
        (f32::from(stem.origin.y) - f32::from(sunday.origin.y)).abs() < 0.5,
        "on the labels' line: {stem:?} {sunday:?}"
    );

    app.open_note("2026-10-30.work.md");
    assert_eq!(
        app.cx.update(|cx| app.pad.read(cx).title()),
        "Friday, 30 October 2026 › work"
    );
    assert!(app.visual().debug_bounds("week-stem").is_some());

    app.click(d(30));
    assert_eq!(app.shown(), Some(Shown::Day(d(30))));
    assert!(app.visual().debug_bounds("week-stem").is_none(), "a day's page: just the week");
    set_now(None);
}

/// The labels are on the window buttons' line, as back and forward are, whether or not dots hang
/// under them; the strip is centred on the window.
#[gpui_kit::test]
fn the_labels_sit_on_the_window_buttons_line(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let on_line = |off: &[f32]| off.len() == 7 && off.iter().all(|o| o.abs() < 0.5);
    let line = app
        .cx
        .update(|cx| f32::from(Style::get(cx).space.window_buttons.y) + 7.);
    for button in ["go-back", "go-forward"] {
        let at = app.visual().debug_bounds(button).unwrap();
        assert!(
            (f32::from(at.center().y) - line).abs() < 0.5,
            "{button} at {at:?}, the line at {line}"
        );
    }

    // Days with dots and without.
    assert_eq!(app.dot_counts(), [0, 1, 2, 0, 4, 1, 0]);
    let off = app.labels_off_line();
    assert!(on_line(&off), "{off:?}");
    let strip = app.visual().debug_bounds("week").unwrap();
    let width = app
        .cx
        .update_window(app.window, |_, window, _| window.viewport_size().width)
        .unwrap();
    assert!(
        (f32::from(strip.center().x) - f32::from(width) / 2.).abs() < 0.5,
        "{strip:?} in a window {width:?} wide"
    );

    // A week with no notes: no dots at all, the labels where they were.
    let empty = date(2026, 11, 11);
    app.cx
        .update_window(app.window, |_, window, cx| {
            app.pad
                .update(cx, |pad, cx| pad.show(Shown::Day(empty), window, cx))
        })
        .unwrap();
    app.settle();
    assert_eq!(app.dot_counts(), [0; 7]);
    let off = app.labels_off_line();
    assert!(on_line(&off), "{off:?}");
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
