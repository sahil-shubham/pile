//! The Write flow through the real window: typing reaches the edit log and the file on its own.

use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use pile::pad::{Pad, SaveState};
use pile_core::log::{Record, history};
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{PileDir, Src};

struct Fixture {
    _dir: tempfile::TempDir,
    pile: PileDir,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

fn open(cx: &mut TestAppContext) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path());
    pile.ensure().unwrap();
    cx.update(pile::init);
    let for_window = pile.clone();
    let (window, pad) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(900.), px(700.)), cx)),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Pad::new(for_window, window, cx)),
        )
        .expect("open window")
    });
    Fixture {
        _dir: dir,
        pile,
        window,
        pad,
    }
}

impl Fixture {
    fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.input(text, cx))
            .unwrap();
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.press(key, cx))
            .unwrap();
    }

    fn page(&self) -> Option<Page> {
        let text = std::fs::read_to_string(self.pile.day_page(day_of(&now()))).ok()?;
        Some(Page::parse(&text))
    }

    fn save_state(&self, cx: &mut TestAppContext) -> SaveState {
        cx.update(|cx| self.pad.read(cx).save_state().clone())
    }

    fn edits(&self) -> Vec<(Src, String)> {
        let page = self.page().expect("today's page exists");
        history(&self.pile.private(), page.id().unwrap())
            .unwrap()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { src, ops, .. } => {
                    Some((src, ops.into_iter().map(|op| op.2).collect()))
                }
                _ => None,
            })
            .collect()
    }
}

fn wait(ms: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn typing_creates_todays_page_through_the_log(cx: &mut TestAppContext) {
    let f = open(cx);
    assert!(f.page().is_none(), "opening writes nothing");
    assert_eq!(f.save_state(cx), SaveState::Empty);

    f.type_text("Morning.", cx);
    wait(150, cx);
    let page = f.page().expect("first keystrokes create the page");
    assert!(
        matches!(f.save_state(cx), SaveState::Saved(_)),
        "creating the page saved it"
    );
    assert_eq!(page.body(), "Morning.");
    assert!(page.field("created").is_some());

    let logged = f.edits();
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
fn the_page_saves_itself_once_typing_pauses(cx: &mut TestAppContext) {
    let f = open(cx);
    f.type_text("one", cx);
    wait(500, cx);
    f.type_text(" two", cx);
    wait(150, cx);
    assert_eq!(
        f.save_state(cx),
        SaveState::Pending,
        "still typing: in the log, not the file"
    );
    assert_eq!(f.page().unwrap().body(), "one");

    wait(400, cx);
    assert_eq!(f.page().unwrap().body(), "one two");
    assert!(matches!(f.save_state(cx), SaveState::Saved(_)));
}

#[gpui_kit::test]
fn undo_is_logged_as_its_own_source(cx: &mut TestAppContext) {
    let f = open(cx);
    f.type_text("keep", cx);
    wait(500, cx);
    f.type_text(" drop", cx);
    wait(500, cx);
    f.press("cmd-z", cx);
    wait(500, cx);

    let shown = cx.update(|cx| f.pad.read(cx).body(cx));
    assert_eq!(
        f.page().unwrap().body(),
        shown,
        "the file holds what the editor shows"
    );
    assert!(f.edits().iter().any(|(src, _)| *src == Src::Undo));
}
