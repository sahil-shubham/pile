//! Keystroke → frame CPU cost of the editor (D21), headless with the real text system: opening a document to its
//! first frame, then a writing session where every keystroke is followed by its frame, on a 25 KB page and a 1 MB
//! document. Prints JSON lines like `crates/pile/benches/frame.rs`; exits non-zero when over D21's budgets. Layout
//! and paint only: no GPU present.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AppContext, AssetSource, Entity, Focusable, HeadlessAppContext, Keystroke, SharedString, Window, px, size};
use pile_editor::{EditorStyle, MarkdownEditor};
use pile_markdown::{Config, Selection, Text};

struct NoAssets;

impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn render(window: &mut Window, cx: &mut gpui::App) {
    window.refresh();
    window.draw(cx).clear(cx);
}

fn pct(samples: &mut [Duration], p: f64) -> Duration {
    samples.sort();
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

#[derive(Clone, Copy)]
enum Event {
    Char(char),
    Key(&'static str),
}

fn chars(text: &'static str) -> impl Iterator<Item = Event> {
    text.chars().map(Event::Char)
}

fn keys(keys: &'static str) -> impl Iterator<Item = Event> {
    keys.split(' ').map(Event::Key)
}

/// About 200 keystrokes: writing at the end, fixing a typo, a list, moving up and down, undo and redo, and typing
/// at the very top, where every block below moves.
fn session() -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    events.extend(keys("cmd-down enter enter"));
    events.extend(chars("Afternoon. The meeting moved, so there is time to think about teh"));
    events.extend(keys("backspace backspace backspace"));
    events.extend(chars("the launch plan and what to cut."));
    events.extend(keys("enter"));
    events.extend(chars("- cut the browser extension"));
    events.extend(keys("enter"));
    events.extend(chars("keep the edit log boring"));
    events.extend(keys("alt-backspace enter enter"));
    // The final line break opens a row of its own, so the item is four rows up.
    events.extend(keys("up up up up cmd-right"));
    events.extend(chars(" today"));
    events.extend(keys("cmd-z cmd-shift-z"));
    events.extend(keys("cmd-up"));
    events.extend(chars("Top of the page note, added later. "));
    events.extend(keys("cmd-down"));
    events.extend(chars(" Done for now."));
    events
}

/// A document of `bytes` bytes made of the kinds of blocks a page has.
fn document(bytes: usize) -> String {
    let unit = "## A heading\n\nMorning pages: what happened, what I'm thinking about, and **what to do next**. \
                Some lines are short, and [a link](https://example.com) sits in this one.\n\n\
                - a list item\n- [ ] a task to come back to\n\n> A quote that is reading matter.\n\n";
    unit.repeat(bytes / unit.len() + 1)
}

/// One list of `bytes` bytes: a single top-level block, the worst case for per-block work.
fn long_list(bytes: usize) -> String {
    let item = "- an item of a very long list, with **some** words and [a link](https://example.com)\n";
    item.repeat(bytes / item.len() + 1)
}

/// Typing in the middle of the long list: a few words, a fix, moving between items.
fn list_session() -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    events.extend(chars(" and some more words in this item"));
    events.extend(keys("backspace backspace backspace alt-backspace"));
    events.extend(keys("down down up"));
    events.extend(chars(" edited"));
    events
}

/// Opens `text` with the caret at `caret`, runs `session` (one frame per event) and hands the document after it
/// to `check`; returns (first frame, keystroke frames).
fn run(text: &str, caret: usize, session: &[Event], check: impl Fn(&str)) -> (Duration, Vec<Duration>) {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| cx.bind_keys(pile_editor::keymap::key_bindings()));
    let start = Instant::now();
    let mut editor: Option<Entity<MarkdownEditor>> = None;
    let handle = cx
        .open_window(size(px(900.), px(820.)), |window, cx| {
            let entity = cx.new(|cx| MarkdownEditor::new(Text::from(text), Arc::new(Config::default()), EditorStyle::default(), window, cx));
            editor = Some(entity.clone());
            entity
        })
        .expect("open the window");
    let editor = editor.expect("the editor was made");
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| {
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        render(window, cx);
    })
    .expect("first frame");
    let first = start.elapsed();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        editor.update(cx, |ed, cx| ed.set_selection(Selection::cursor(caret), true, cx));
        render(window, cx);
    })
    .expect("place the caret");
    let shaped_before = cx.update(|cx| editor.read(cx).shaped_units());
    let mut frames = Vec::new();
    for &event in session {
        let start = Instant::now();
        cx.update_window(window, |_, window, cx| {
            let keystroke = match event {
                Event::Char(c) => {
                    let mut k = Keystroke::parse(&c.to_string()).expect("a character is a keystroke");
                    k.key_char = Some(c.to_string());
                    k
                }
                Event::Key(k) => Keystroke::parse(k).expect("a key").with_simulated_ime(),
            };
            window.dispatch_keystroke(keystroke, cx);
            render(window, cx);
        })
        .expect("a frame");
        frames.push(start.elapsed());
        cx.advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    }
    // The session must have done what a person would see, or the timings mean nothing.
    check(&cx.update(|cx| editor.read(cx).text().to_string()));
    // Each typed character reshaped its unit inside the timed frame: layout really ran.
    let typed = session.iter().filter(|e| matches!(e, Event::Char(_))).count() as u64;
    let shaped = cx.update(|cx| editor.read(cx).shaped_units()) - shaped_before;
    assert!(shaped >= typed, "{shaped} units shaped for {typed} characters");
    (first, frames)
}

fn main() {
    let mut failed = false;
    let mut report = |name: &str, value: Duration, budget_ms: Option<f64>| {
        let ms = value.as_secs_f64() * 1e3;
        let over = budget_ms.is_some_and(|b| ms > b);
        failed |= over;
        println!(r#"{{"bench":"{name}","value":{:.2},"unit":"ms","budget":{},"over":{over}}}"#, ms, budget_ms.map_or("null".into(), |b| b.to_string()));
    };
    let page_check = |body: &str| {
        // ⌘↑ goes to where the first heading's text starts, after its hidden `## `.
        assert!(body.starts_with("## Top of the page note, added later. A heading"), "{}", &body[..80]);
        assert!(body.ends_with("Done for now."), "{}", &body[body.len().saturating_sub(200)..]);
        assert!(body.contains("- cut the browser extension\n- keep the edit log  today\n"), "{}", &body[body.len().saturating_sub(300)..]);
    };
    // D21: ≤ 2 ms p99 at 25 KB, ≤ 4 ms p99 at 1 MB, ≤ 50 ms to the first frame of 1 MB.
    for (label, bytes, p99_budget, first_budget) in [("25kb", 25 * 1024, 2.0, None), ("1mb", 1024 * 1024, 4.0, Some(50.0))] {
        let (first, mut frames) = run(&document(bytes), 0, &session(), page_check);
        report(&format!("first_render_{label}"), first, first_budget);
        report(&format!("keystroke_frame_p50_{label}"), pct(&mut frames, 0.5), None);
        report(&format!("keystroke_frame_p99_{label}"), pct(&mut frames, 0.99), Some(p99_budget));
        report(&format!("keystroke_frame_worst_{label}"), *frames.last().expect("frames"), None);
    }
    // Typing in the middle of one long list, which is one block. A keystroke reparses the whole list (D7, Lezer's
    // rule: a list continues across blank lines), budgeted at 150 KB (`parse_list_150kb_keystroke_p99_us`); the
    // 1 MB list is reported to watch that linear cost, not budgeted.
    for (label, bytes, p99_budget) in [("150kb_list", 150 * 1024, Some(4.0)), ("1mb_list", 1024 * 1024, None)] {
        let list = long_list(bytes);
        let middle = list[..list.len() / 2].rfind(" words").expect("an item") + " words".len();
        let (first, mut frames) = run(&list, middle, &list_session(), |body| assert!(body.contains(" edited"), "the session typed nothing"));
        report(&format!("first_render_{label}"), first, Some(50.0));
        report(&format!("keystroke_frame_p50_{label}"), pct(&mut frames, 0.5), None);
        report(&format!("keystroke_frame_p99_{label}"), pct(&mut frames, 0.99), p99_budget);
        report(&format!("keystroke_frame_worst_{label}"), *frames.last().expect("frames"), None);
    }
    std::process::exit(i32::from(failed));
}
