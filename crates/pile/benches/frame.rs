//! Rendering cost of the real pile window on a 25 KB page, measured headlessly with the real
//! text system: opening to the first frame, then keystroke-to-frame while typing at the end.
//! Prints JSON lines; exits non-zero if over budget. Layout and paint only: no GPU present.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, AssetSource, HeadlessAppContext, Result, SharedString, WindowBounds, px, size,
};
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn pct(samples: &mut [Duration], p: f64) -> Duration {
    samples.sort();
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

fn main() {
    let budgets: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/budgets.json"),
        )
        .expect("bench/budgets.json"),
    )
    .unwrap();
    let mut failed = false;
    let mut report = |name: &str, value: f64, unit: &str, budget_key: &str| {
        let budget = budgets[budget_key].as_f64();
        let over = budget.is_some_and(|b| value > b);
        failed |= over;
        println!(
            "{}",
            serde_json::json!({"bench": name, "value": (value * 100.0).round() / 100.0, "unit": unit, "budget": budget, "over": over})
        );
    };

    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let para = "Morning pages: what happened, what I'm thinking about, and what to do next. \
                Some lines are short.\n- a list item\n- [ ] a task to come back to\n\n";
    let mut page = Page::new(ulid_like(), &now());
    page.set_body(para.repeat(25 * 1024 / para.len()));
    std::fs::write(pile.day_page(day_of(&now())), page.text()).unwrap();

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(pile::init);

    let start = Instant::now();
    let (handle, pad) = cx
        .update(|cx| {
            let mut options = pile::window_options(true, cx);
            options.window_bounds = Some(WindowBounds::Windowed(gpui_kit::Bounds {
                origin: Default::default(),
                size: size(px(900.), px(820.)),
            }));
            options.show = false;
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Pad::today(pile.clone(), window, cx))
            })
        })
        .unwrap();
    // Opening a window lays out and paints its first frame; this covers opening the page too.
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    report(
        "first_render_25kb",
        start.elapsed().as_secs_f64() * 1e3,
        "ms",
        "first_render_25kb_ms",
    );

    // A writing session on that page, one event per keystroke, each followed by its frame:
    // typing at the end, fixing typos, moving around, undo/redo, pasting, and typing at the top
    // (where every line below moves).
    let mut frames = Vec::new();
    let mut frame_for = |cx: &mut HeadlessAppContext, event: Event| {
        let start = Instant::now();
        cx.update_window(handle, |_, window, cx| {
            match event {
                Event::Char(c) => window.input(c, cx),
                Event::Key(k) => window.press(k, cx),
            }
            window.render_frame(cx);
        })
        .unwrap();
        frames.push(start.elapsed());
        // Let the edit log and autosave run between keystrokes, as they would.
        cx.advance_clock(std::time::Duration::from_millis(60));
        cx.run_until_parked();
    };
    cx.update(|cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "> A pasted quote that runs long enough to wrap onto a second line in the column.\n"
                .into(),
        ))
    });
    for event in session() {
        frame_for(&mut cx, event);
    }
    // The session must have done what a person would see, or the timings mean nothing.
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|cx| pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
    cx.run_until_parked();
    cx.update(|cx| pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
    let saved = std::fs::read_to_string(pile.day_page(day_of(&now()))).unwrap();
    let body = Page::parse(&saved).body().to_owned();
    assert!(body.starts_with("Top of the page note, added later. Morning pages"));
    assert!(
        body.contains(
            "- cut the browser extension\n- keep the edit log boring today\n\n> A pasted quote"
        ),
        "{}",
        &body[body.len().saturating_sub(400)..]
    );
    assert!(
        body.ends_with("That one is right. Done for now."),
        "{}",
        &body[body.len() - 80..]
    );
    let events = frames.len();
    let p50 = pct(&mut frames, 0.5);
    let p99 = pct(&mut frames, 0.99);
    let worst = *frames.last().unwrap();
    report("session_keystrokes", events as f64, "events", "");
    report("keystroke_frame_p50", p50.as_secs_f64() * 1e3, "ms", "");
    report(
        "keystroke_frame_p99",
        p99.as_secs_f64() * 1e3,
        "ms",
        "keystroke_frame_p99_ms",
    );
    report("keystroke_frame_worst", worst.as_secs_f64() * 1e3, "ms", "");

    std::process::exit(i32::from(failed));
}

/// A fixed, valid id: benches shouldn't depend on randomness.
fn ulid_like() -> ulid::Ulid {
    ulid::Ulid::from_parts(1_760_000_000_000, 42)
}

#[derive(Clone, Copy)]
enum Event {
    Char(&'static str),
    Key(&'static str),
}

fn chars(text: &'static str) -> impl Iterator<Item = Event> {
    text.char_indices()
        .map(move |(i, c)| Event::Char(&text[i..i + c.len_utf8()]))
}

fn keys(keys: &'static str) -> impl Iterator<Item = Event> {
    keys.split(' ').map(Event::Key)
}

/// About 250 keystrokes of a realistic session.
fn session() -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    // Writing at the end of the page.
    events.extend(keys("enter enter"));
    events.extend(chars(
        "Afternoon. The meeting moved, so there is time to think about teh",
    ));
    events.extend(keys("backspace backspace backspace"));
    events.extend(chars("the launch plan and what to cut."));
    events.extend(keys("enter"));
    events.extend(chars("- cut the browser extension"));
    // The next bullet arrives by itself; two Enters end the list.
    events.extend(keys("enter"));
    events.extend(chars("keep the edit log boring boring"));
    events.extend(keys("alt-backspace backspace enter enter"));
    // A pasted quote and a reply.
    events.extend(keys("cmd-v"));
    events.extend(chars("That one is right."));
    // Moving around: back up a few lines, add a word, undo it, redo it.
    events.extend(keys("up up up end"));
    events.extend(chars(" today"));
    events.extend(keys("cmd-z cmd-shift-z"));
    // Typing at the very top: everything below moves.
    events.extend(keys("cmd-up"));
    events.extend(chars("Top of the page note, added later. "));
    events.extend(keys("cmd-down"));
    events.extend(chars(" Done for now."));
    events
}
