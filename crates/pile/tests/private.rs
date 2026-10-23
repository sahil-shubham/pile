//! Private mode through a real (headless) window: View → Private Mode makes up every word that's
//! shown, ticks its menu item, and never touches what's written; each time it's turned on the words
//! come out differently.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, OwnedMenuItem, TestAppContext};
use gpui_kit::base::input::DisplayTransform;
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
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
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
        _dir: dir,
    }
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(50);
    }

    fn toggle(&mut self) {
        self.cx.dispatch_action(self.window, pile::TogglePrivate);
        self.wait(16);
    }

    /// What the page's editor is shown in place of `text`, as it shapes a line.
    fn shown(&mut self, text: &str) -> String {
        self.cx.update(|cx| {
            match cx.try_global::<DisplayTransform>().and_then(|t| t.0.clone()) {
                Some(transform) => transform(text),
                None => text.to_owned(),
            }
        })
    }

    fn ticked(&mut self) -> bool {
        self.cx.update(|cx| {
            cx.get_menus()
                .unwrap()
                .iter()
                .flat_map(|menu| menu.items.iter())
                .any(|item| {
                    matches!(item, OwnedMenuItem::Action { name, checked, .. }
                        if name == "Private Mode" && *checked)
                })
        })
    }

    fn on_disk(&self) -> String {
        let path = self.pile.day_page(day_of(&now()));
        Page::parse(&std::fs::read_to_string(path).unwrap())
            .body()
            .to_owned()
    }
}

#[gpui_kit::test]
fn private_mode_changes_what_is_shown_and_never_what_is_written(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.cx.update(pile::set_menus);
    app.type_text("Fundraise plan with Ana");
    assert_eq!(app.shown("Fundraise plan"), "Fundraise plan");
    assert!(!app.ticked());

    app.toggle();
    assert!(app.ticked());
    let first = app.shown("Fundraise plan");
    assert_ne!(first, "Fundraise plan");
    assert_eq!(first.len(), "Fundraise plan".len());
    // Writing goes on as usual, and the file gets what was typed.
    app.type_text(", then Priya");
    app.wait(1_000);
    assert_eq!(app.on_disk(), "Fundraise plan with Ana, then Priya");

    app.toggle();
    assert!(!app.ticked());
    assert_eq!(app.shown("Fundraise plan"), "Fundraise plan");

    // A new key each time: screenshots from two showings can't be matched up.
    app.toggle();
    assert_ne!(app.shown("Fundraise plan"), first);
}
