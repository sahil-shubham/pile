//! The Write flow through the real window: typing reaches the edit log and the file.

use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use pile::pad::Pad;
use pile_core::log::{Record, history};
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{PileDir, Src};

fn open(cx: &mut TestAppContext, pile: &PileDir) -> (AnyWindowHandle, Entity<Pad>) {
    cx.update(pile::init);
    let pile = pile.clone();
    let (window, pad) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(900.), px(700.)), cx)),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Pad::new(pile, window, cx)),
        )
        .expect("open window")
    });
    (window, pad)
}

fn tick(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
}

fn today_page(pile: &PileDir) -> Option<Page> {
    let text = std::fs::read_to_string(pile.day_page(day_of(&now()))).ok()?;
    Some(Page::parse(&text))
}

fn edits(pile: &PileDir) -> Vec<(Src, String)> {
    let page = today_page(pile).expect("today's page exists");
    history(&pile.private(), page.id().unwrap())
        .unwrap()
        .into_iter()
        .filter_map(|r| match r {
            Record::Edit { src, ops, .. } => Some((src, ops.into_iter().map(|op| op.2).collect())),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn typing_creates_todays_page_through_the_log(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path());
    pile.ensure().unwrap();
    let (window, _) = open(cx, &pile);
    assert!(today_page(&pile).is_none(), "opening writes nothing");

    cx.update_window(window, |_, window, cx| window.input("Morning.", cx))
        .unwrap();
    tick(cx);
    let page = today_page(&pile).expect("first keystrokes create the page");
    assert_eq!(page.body(), "Morning.");
    assert!(page.field("created").is_some());

    let logged = edits(&pile);
    assert_eq!(
        logged.first().map(|e| e.0),
        Some(Src::Meta),
        "frontmatter is the first edit"
    );
    assert!(
        logged
            .iter()
            .any(|(src, text)| *src == Src::Key && text.contains("Morning"))
    );
}

#[gpui_kit::test]
fn save_shortcut_writes_the_latest_typing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path());
    pile.ensure().unwrap();
    let (window, _) = open(cx, &pile);

    cx.update_window(window, |_, window, cx| window.input("one", cx))
        .unwrap();
    tick(cx);
    cx.update_window(window, |_, window, cx| window.input(" two", cx))
        .unwrap();
    cx.update_window(window, |_, window, cx| window.press("cmd-s", cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(today_page(&pile).unwrap().body(), "one two");
}

#[gpui_kit::test]
fn undo_is_logged_as_its_own_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path());
    pile.ensure().unwrap();
    let (window, pad) = open(cx, &pile);

    cx.update_window(window, |_, window, cx| window.input("keep", cx))
        .unwrap();
    tick(cx);
    cx.update_window(window, |_, window, cx| window.input(" drop", cx))
        .unwrap();
    tick(cx);
    cx.update_window(window, |_, window, cx| window.press("cmd-z", cx))
        .unwrap();
    tick(cx);
    cx.update_window(window, |_, window, cx| window.press("cmd-s", cx))
        .unwrap();
    cx.run_until_parked();

    let shown = cx.update(|cx| pad.read(cx).body(cx));
    assert_eq!(
        today_page(&pile).unwrap().body(),
        shown,
        "the file holds what the editor shows"
    );
    assert!(edits(&pile).iter().any(|(src, _)| *src == Src::Undo));
}
