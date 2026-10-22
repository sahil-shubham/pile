//! The page's text size: ⌘= / ⌘- step it through the sizes and stop at either end, ⌘0 puts it
//! back; the page follows at once, the column keeps about as many characters a line, and the
//! size is the same after pile starts again.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use pile::pad::Pad;
use pile::settings::Settings;
use pile::style::Style;
use pile_core::PileDir;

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
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.cx.executor().advance_clock(Duration::from_millis(90));
        self.cx.run_until_parked();
    }

    /// The page's text size.
    fn size(&mut self) -> f32 {
        self.cx
            .update(|cx| f32::from(Style::get(cx).type_.body_size))
    }

    /// How many characters a line of the column holds in a window `width` wide.
    fn characters(&mut self, width: f32) -> f32 {
        self.cx.update(|cx| {
            let column = self.pad.read(cx).column(gpui_kit::px(width), cx);
            column.text / Style::get(cx).space.cell
        })
    }

    /// The height of the page's first line on screen.
    fn line_height(&mut self) -> f32 {
        self.cx.update(|cx| {
            let bounds = self.pad.read(cx).bounds_at(0, cx).expect("laid out");
            f32::from(bounds.size.height)
        })
    }
}

#[gpui_kit::test]
fn text_size_steps_through_the_sizes_and_is_kept_after_a_relaunch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let mut app = launch(cx, &pile);
    app.cx.simulate_input(app.window, "a line");
    app.keys("cmd-0");
    assert_eq!(app.size(), 16.);
    let (characters, line) = (app.characters(1200.), app.line_height());

    app.keys("cmd-=");
    assert_eq!(app.size(), 18.);
    app.keys("cmd-+");
    assert_eq!(app.size(), 20.);
    assert!(app.line_height() > line, "the page itself is bigger");
    let now = app.characters(1200.);
    assert!(
        (now - characters).abs() <= 1.,
        "a line holds about as many characters: {characters} then {now}"
    );
    assert_eq!(Settings::load(&pile).editor.text_size, 20.);

    // At either end it goes no further.
    for _ in 0..12 {
        app.keys("cmd--");
    }
    assert_eq!(app.size(), 12.);
    for _ in 0..12 {
        app.keys("cmd-=");
    }
    assert_eq!(app.size(), 28.);
    app.keys("cmd-0");
    assert_eq!(app.size(), 16.);
    assert_eq!(app.line_height(), line);
    app.keys("cmd--");
    assert_eq!(app.size(), 15.);

    // pile started again opens at that size; settings from before text sizes existed read as 16.
    app.cx.update(|cx| cx.shutdown());
    app.cx.run_until_parked();
    let mut later = app.cx.new_app();
    let again = launch(&mut later, &pile);
    let size = again
        .cx
        .update(|cx| f32::from(Style::get(cx).type_.body_size));
    assert_eq!(size, 15.);
    std::fs::write(
        pile.private().join("settings.json"),
        r#"{"editor":{"vim":false}}"#,
    )
    .unwrap();
    assert_eq!(Settings::load(&pile).editor.text_size, 16.);
}
