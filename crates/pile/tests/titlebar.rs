//! The title bar is a view of its own, replayed from its last paint until something it shows
//! changes (`pad/titlebar.rs`). Each thing it shows reaches it when it changes, drawn again and
//! on screen; typing, which changes none of them, never draws it again. Through the real window
//! and a pile in a temporary folder, on Thursday 29 October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Hsla, Modifiers, Pixels, Point,
    TestAppContext, VisualTestContext,
};
use jiff::Zoned;
use pile::pad::{Pad, SaveState};
use pile::style::{Appearance, Style};
use pile_core::PileDir;
use pile_core::time::set_now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

fn at(time: &str) -> Zoned {
    time.parse().unwrap()
}

/// Today's page (not yet written), yesterday's and a note.
fn launch<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> App<'a> {
    set_now(Some(at("2026-10-29T10:00[Asia/Kolkata]")));
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    std::fs::write(pile.days().join("2026-10-28.md"), "Yesterday.\n").unwrap();
    std::fs::create_dir_all(pile.root().join("notes")).unwrap();
    std::fs::write(pile.root().join("notes/Reading.md"), "Books.\n").unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.update_window(main.window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let mut app = App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    };
    app.settle();
    app
}

impl App<'_> {
    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn visual(&mut self) -> VisualTestContext {
        VisualTestContext::from_window(self.window, self.cx)
    }

    fn drawn(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.visual().debug_bounds(selector)
    }

    /// How many times the title bar has been drawn rather than replayed.
    fn renders(&mut self) -> usize {
        self.cx.update(|cx| self.pad.read(cx).titlebar_renders(cx))
    }

    /// Whether `change` draws the title bar again.
    fn draws_again(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.renders();
        change(self);
        self.settle();
        self.renders() > before
    }

    fn open(&mut self, rel: &str) {
        let path = self.pile.root().join(rel);
        self.cx.update(|cx| pile::windows::open(&path, None, cx));
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.cx.simulate_input(self.window, &ch.to_string());
            self.cx.run_until_parked();
        }
        self.settle();
    }

    fn pointer(&mut self, at: Point<Pixels>) {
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
            self.cx
                .update_window(self.window, |_, window, cx| window.simulate_next_frame(cx))
                .unwrap();
            self.cx.run_until_parked();
            left -= step;
        }
    }

    /// The tint painted behind a button, if any.
    fn tint(&mut self, selector: &'static str) -> Option<Hsla> {
        let at = self.drawn(selector).expect("drawn");
        self.cx
            .update_window(self.window, |_, window, _| {
                let scale = window.scale_factor();
                window.painted_quads().into_iter().find_map(|q| {
                    let b = q.bounds;
                    let same = (b.origin.x.as_f32() / scale - f32::from(at.left())).abs() < 0.5
                        && (b.origin.y.as_f32() / scale - f32::from(at.top())).abs() < 0.5
                        && (b.size.width.as_f32() / scale - f32::from(at.size.width)).abs() < 0.5;
                    same.then(|| q.background.as_solid()).flatten()
                })
            })
            .unwrap()
    }

    fn page_centre(&mut self) -> Point<Pixels> {
        self.cx
            .update(|cx| self.pad.read(cx).view_bounds(cx).center())
    }
}

#[gpui_kit::test]
fn typing_never_draws_the_title_bar_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // On today's page once it has writing (its dot is in), and on a note.
    app.type_text("Morning. ");
    let before = app.renders();
    app.type_text("The garden, then the post office");
    app.cx
        .simulate_keystrokes(app.window, "enter backspace left right");
    app.settle();
    assert_eq!(app.renders(), before, "on a day page");

    app.open("notes/Reading.md");
    let before = app.renders();
    app.type_text("Two more on the list.");
    assert_eq!(app.renders(), before, "on a note");
    // It's on screen all the same: replayed, not gone.
    assert!(app.drawn("go-back").is_some());
    assert!(app.drawn("share-button").is_some());
    set_now(None);
}

#[gpui_kit::test]
fn the_page_shown_and_the_history_reach_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert!(app.drawn("week").is_some(), "today's week");
    assert!(
        app.draws_again(|app| app.open("notes/Reading.md")),
        "a note opened"
    );
    assert!(app.drawn("week").is_none(), "the note's name instead");
    assert!(app.drawn("share-button").is_some());
    // Back has somewhere to go now: it lights up under the pointer.
    let over = app.drawn("go-back").unwrap().center();
    app.pointer(over);
    app.frames(300);
    assert!(app.tint("go-back").is_some());
    assert!(app.draws_again(|app| {
        app.cx.simulate_keystrokes(app.window, "cmd-[");
    }));
    assert!(app.drawn("week").is_some(), "back on today's week");
    assert!(app.drawn("share-button").is_none());
    set_now(None);
}

#[gpui_kit::test]
fn the_week_strip_its_dots_and_its_fade_reach_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // The open day's page gets its dot with its first letter, before its file is made.
    assert!(
        app.draws_again(|app| app.type_text("M")),
        "the first letter"
    );
    // The pointer over the strip brightens it, a frame at a time.
    let week = app.drawn("week").unwrap().center();
    assert!(app.draws_again(|app| {
        app.pointer(week);
        app.frames(200);
    }));
    let page = app.page_centre();
    assert!(app.draws_again(|app| {
        app.pointer(page);
        app.frames(300);
    }));
    // A stem made elsewhere, listed when the window comes back to the front.
    std::fs::write(app.pile.days().join("2026-10-29.work.md"), "Standup.\n").unwrap();
    assert!(app.draws_again(|app| {
        app.visual().deactivate_window();
        app.cx
            .update_window(app.window, |_, window, _| window.activate_window())
            .unwrap();
    }));
    // Midnight: the next day is today's, in the strip.
    assert!(app.draws_again(|app| {
        set_now(Some(at("2026-10-30T00:00:30[Asia/Kolkata]")));
        app.type_text(" ");
    }));
    set_now(None);
}

#[gpui_kit::test]
fn the_buttons_fades_and_the_sidebar_reach_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let full = app
        .cx
        .update(|cx| Style::get(cx).palette.faint.opacity(0.22));
    let over = app.drawn("toggle-sidebar").unwrap().center();
    app.pointer(over);
    app.frames(200);
    assert_eq!(app.tint("toggle-sidebar"), Some(full), "lit");
    let page = app.page_centre();
    app.pointer(page);
    app.frames(300);
    assert_eq!(app.tint("toggle-sidebar"), None, "dim again");
    assert!(app.draws_again(|app| {
        app.cx.simulate_keystrokes(app.window, "cmd-shift-l");
    }));
    assert!(app.cx.update(|cx| app.pad.read(cx).sidebar().is_some()));
    assert!(app.draws_again(|app| {
        app.cx.simulate_keystrokes(app.window, "cmd-shift-l");
    }));
    set_now(None);
}

#[gpui_kit::test]
fn a_failed_save_reaches_the_title_bar(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // Today's page, not yet written: its first save is the first into the log, which can't be
    // written.
    assert!(app.drawn("save-state").is_none());
    let log = app.pile.private().join("log");
    std::fs::create_dir_all(&log).unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o500)).unwrap();
    app.type_text("Morning ");
    app.cx.executor().advance_clock(Duration::from_millis(500));
    app.settle();
    let failed = app.cx.update(|cx| app.pad.read(cx).save_state().clone());
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(failed, SaveState::Failed(_)), "{failed:?}");
    assert!(
        app.drawn("save-state").is_some(),
        "Not saved: … in the title bar"
    );
    set_now(None);
}

#[gpui_kit::test]
fn a_failed_backup_reaches_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert!(app.drawn("save-state").is_none());
    assert!(app.draws_again(|app| {
        app.cx.update(|cx| {
            cx.set_global(pile::backup::BackupStatus {
                last: None,
                error: Some("the folder is gone".into()),
            })
        });
    }));
    assert!(app.drawn("save-state").is_some(), "Not backed up: …");
    set_now(None);
}

#[gpui_kit::test]
fn private_mode_and_the_appearance_reach_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.open("notes/Reading.md");
    assert!(app.draws_again(|app| app.cx.update(pile::private::toggle)));
    assert!(app.draws_again(|app| app.cx.update(pile::private::toggle)));
    let now = app.cx.update(|cx| Style::get(cx).appearance);
    let other = if now == Appearance::Light {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    assert!(app.draws_again(|app| {
        app.cx.update(|cx| {
            pile::style::set(other, cx);
        });
    }));
    set_now(None);
}

#[gpui_kit::test]
fn today_reaches_the_title_bar_of_a_note_left_open_overnight(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.open("notes/Reading.md");
    assert!(app.drawn("today-cue").is_none());
    // Away all night, the Mac awake: the minute check finds a new day.
    app.visual().deactivate_window();
    app.settle();
    set_now(Some(at("2026-10-30T09:00[Asia/Kolkata]")));
    assert!(app.draws_again(|app| {
        app.cx.executor().advance_clock(Duration::from_secs(61));
    }));
    assert!(app.drawn("today-cue").is_some(), "Today →");
    set_now(None);
}

#[gpui_kit::test]
fn sharing_reaches_the_title_bar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // Shared before: the registry says so, read as the note opens.
    std::fs::write(app.pile.root().join("notes/Other.md"), "Peas.\n").unwrap();
    pile::share::Registry {
        shares: vec![pile::share::Entry {
            note: "notes/Reading.md".into(),
            id: pile_share::ShareId::from_bytes([7; 16]),
            title: "Reading".into(),
            url: "file:///x".into(),
            place: "folder".into(),
            index: false,
            updated: 0,
        }],
    }
    .save(&app.pile)
    .unwrap();
    app.open("notes/Reading.md");
    assert!(app.drawn("shared-dot").is_some(), "the dot");
    let shared = app.renders();
    app.open("notes/Other.md");
    assert!(app.renders() > shared);
    assert!(app.drawn("shared-dot").is_none());
    set_now(None);
}
