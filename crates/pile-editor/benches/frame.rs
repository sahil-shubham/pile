//! Keystroke → frame CPU cost of the editor (D21), headless with the real text system: opening a document to its
//! first frame, then a writing session where every keystroke is followed by its frame, on a 25 KB page and a 1 MB
//! document, with an input-method composition in it (`typora-bugs.md` row 118: Typora lagged while composing).
//! Prints JSON lines like `crates/pile/benches/frame.rs`; exits non-zero when over D21's budgets. Layout and paint
//! only: no GPU present.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, AppContext, AssetSource, Entity, EntityInputHandler, Focusable, HeadlessAppContext, Keystroke, SharedString, Window, px,
    size,
};
use pile_editor::{CodeClass, Direction, EditorStyle, Highlighter, ImageSource, MarkdownEditor, ViewConfig};
use pile_markdown::search::SearchQuery;
use pile_markdown::{Config, Selection, Text};

#[path = "support/fixture_images.rs"]
mod fixture_images;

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
    /// An input method's composition update, its caret at the end of the marked text.
    Mark(&'static str),
    /// An input method's commit.
    Commit(&'static str),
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
    events.extend(chars(" Done for now. "));
    // Kotoeri romaji → kana → kanji (`e4/ime.md` §6.1): every update re-lays out the unit, with the reveal frozen.
    events.extend(KOTOERI.map(Event::Mark));
    events.push(Event::Commit("日本"));
    events
}

/// The marked text of each update of a Kotoeri composition of 日本.
const KOTOERI: [&str; 7] = ["n", "に", "にほ", "にほn", "にほん", "日本", "二本"];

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

/// A table of `rows` body rows and `columns` columns, column `wide` holding a sentence long enough to wrap.
fn table(rows: usize, columns: usize, wide: usize) -> String {
    let row = |cell: &dyn Fn(usize) -> String| (0..columns).map(|c| format!("| {} ", cell(c))).collect::<String>() + "|\n";
    let mut out = row(&|c| format!("Column {c}"));
    out.push_str(&row(&|_| "---".to_string()));
    for r in 0..rows {
        out.push_str(&row(&|c| if c == wide { format!("row {r}: a longer note with **some** words that wraps in its cell") } else { format!("r{r} c{c}") }));
    }
    out
}

/// Typing in a table cell (`e6/tables.md` §5 B1): words, a fix, moving between rows and cells.
fn cell_session() -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    events.extend(chars(" and some more words in this cell"));
    events.extend(keys("backspace backspace backspace alt-backspace"));
    // ⇧⇥ selects the cell's text (Typora); → collapses the selection to its end before typing on.
    events.extend(keys("down down up tab shift-tab right"));
    events.extend(chars(" edited"));
    events
}

/// A note with one long code block: Sahil's largest fence is 103 KB and 1,290 lines (`e6/code-images.md` §1.3).
fn code_block(bytes: usize) -> String {
    let line = "    let total = items.iter().map(|x| x.len() * 2).sum::<usize>(); // \"count\" 42\n";
    format!("Notes before the code.\n\n```rust\n{}```\n\nAfter it.\n", line.repeat(bytes / line.len() + 1))
}

/// Typing in the middle of the code block.
fn code_session() -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    events.extend(chars(" + extra(1)"));
    events.extend(keys("backspace backspace backspace alt-backspace"));
    events.extend(keys("down down up"));
    events.extend(chars(" // edited"));
    events
}

/// A highlighter that classes every word, about as fine-grained as a grammar: the bench measures what the editor
/// does on the UI thread around it (the texts sent, classes mapped through each edit, the lines reshaped when a
/// result lands); pile's real highlighter runs off the UI thread and is measured on its own
/// (`crates/pile/examples/highlight_eval.rs`).
struct Words;

impl Highlighter for Words {
    fn highlight(&self, _: Option<&str>, text: &str) -> Vec<(std::ops::Range<usize>, CodeClass)> {
        let mut out = Vec::new();
        let mut start = None;
        for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
            match (start, c.is_alphanumeric()) {
                (None, true) => start = Some(i),
                (Some(s), false) => {
                    let word = &text[s..i];
                    let class = if word.starts_with(|c: char| c.is_ascii_digit()) {
                        CodeClass::Number
                    } else if word == "let" {
                        CodeClass::Keyword
                    } else {
                        CodeClass::Function
                    };
                    out.push((s..i, class));
                    start = None;
                }
                _ => {}
            }
        }
        out
    }
}

/// Opens `text` with the caret at `caret`, runs `session` (one frame per event) and hands the document after it
/// to `check`; returns (first frame, keystroke frames, composition frames).
#[allow(clippy::type_complexity)]
fn run(
    text: &str,
    caret: usize,
    session: &[Event],
    highlighter: Option<Arc<dyn Highlighter>>,
    images: Option<Arc<dyn ImageSource>>,
    check: impl Fn(&str),
) -> (Duration, Vec<Duration>, Vec<Duration>) {
    run_with(ViewConfig::default(), text, caret, session, highlighter, images, check)
}

/// [`run`] with the view's settings `view` (focus and typewriter mode).
#[allow(clippy::type_complexity)]
fn run_with(
    view: ViewConfig,
    text: &str,
    caret: usize,
    session: &[Event],
    highlighter: Option<Arc<dyn Highlighter>>,
    images: Option<Arc<dyn ImageSource>>,
    check: impl Fn(&str),
) -> (Duration, Vec<Duration>, Vec<Duration>) {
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
            let entity = cx.new(|cx| {
                let mut ed = MarkdownEditor::new(Text::from(text), Arc::new(Config::default()), EditorStyle::default(), window, cx);
                ed.set_highlighter(highlighter, cx);
                ed.set_image_source(images, cx);
                ed.set_view_config(view, cx);
                ed
            });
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
        // Kana and kanji come from fallback fonts that CoreText picks by the string around them (kanji after kana
        // read as Japanese, alone as the system's Han default) and loads the first time the process draws them:
        // 2–18 ms here for `日本` alone, once per launch, a cost of the script and not of composing. The same
        // composition drawn and cancelled in body text at the end pays it before the timed frames, as the first
        // frame paid it for the document's own text, and leaves the document and its history as they were.
        let end = editor.read(cx).text().len();
        editor.update(cx, |ed, cx| ed.set_selection(Selection::cursor(end), true, cx));
        render(window, cx);
        for text in KOTOERI {
            editor.update(cx, |ed, cx| ed.replace_and_mark_text_in_range(None, text, None, window, cx));
            render(window, cx);
        }
        editor.update(cx, |ed, cx| ed.replace_and_mark_text_in_range(None, "", None, window, cx));
        editor.update(cx, |ed, cx| ed.set_selection(Selection::cursor(caret), true, cx));
        render(window, cx);
    })
    .expect("place the caret");
    let shaped_before = cx.update(|cx| editor.read(cx).shaped_units());
    let mut frames = Vec::new();
    let mut composing = Vec::new();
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
                Event::Mark(text) => {
                    let n = text.encode_utf16().count();
                    editor.update(cx, |ed, cx| ed.replace_and_mark_text_in_range(None, text, Some(n..n), window, cx));
                    render(window, cx);
                    return;
                }
                Event::Commit(text) => {
                    editor.update(cx, |ed, cx| ed.replace_text_in_range(None, text, window, cx));
                    render(window, cx);
                    return;
                }
            };
            window.dispatch_keystroke(keystroke, cx);
            render(window, cx);
        })
        .expect("a frame");
        match event {
            Event::Mark(_) | Event::Commit(_) => composing.push(start.elapsed()),
            _ => frames.push(start.elapsed()),
        }
        cx.advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
    }
    // The session must have done what a person would see, or the timings mean nothing.
    check(&cx.update(|cx| editor.read(cx).text().to_string()));
    // Each typed character reshaped its unit inside the timed frame: layout really ran.
    let typed = session.iter().filter(|e| matches!(e, Event::Char(_))).count() as u64;
    let shaped = cx.update(|cx| editor.read(cx).shaped_units()) - shaped_before;
    assert!(shaped >= typed, "{shaped} units shaped for {typed} characters");
    (first, frames, composing)
}

/// What the find bar costs on a big page (`e7/modes-find.md` §3.6, row 114).
struct FindCosts {
    /// The UI thread's part of each query key: `set_search` and the frame after it.
    keys: Vec<Duration>,
    /// The first query's search, from the key to the matches landing: the search text made for every block.
    cold: Duration,
    /// A later query's, over the cached search text.
    warm: Duration,
    /// ⌘G steps through "e" (thousands of matches painted), each with its frame.
    steps: Vec<Duration>,
    /// The count the densest query showed.
    label: String,
}

/// Opens `text`, types a five-letter query into the find bar one key at a time (a frame after each, the search off
/// the UI thread), then searches "e" and steps through it with ⌘G.
fn find_bench(text: &str) -> FindCosts {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_platform::current_headless_renderer,
    );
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
    let frame = |cx: &mut HeadlessAppContext| cx.update_window(window, |_, window, cx| render(window, cx)).expect("a frame");
    frame(&mut cx);
    cx.run_until_parked();
    let search = |cx: &mut HeadlessAppContext, query: &str| {
        let start = Instant::now();
        cx.update(|cx| editor.update(cx, |ed, cx| ed.set_search(SearchQuery::new(query), cx)));
        frame(cx);
        let key = start.elapsed();
        cx.run_until_parked();
        (key, start.elapsed())
    };
    let mut keys = Vec::new();
    let mut landed = Vec::new();
    for n in 1..=5 {
        let (key, all) = search(&mut cx, &"morni"[..n]);
        keys.push(key);
        landed.push(all);
    }
    assert!(cx.update(|cx| editor.read(cx).search_status().count) > 0, "the query found nothing");
    let (_, warm) = search(&mut cx, "pages");
    let (_, _) = search(&mut cx, "e");
    let label = cx.update(|cx| editor.read(cx).search_status().label());
    let mut steps = Vec::new();
    for _ in 0..60 {
        let start = Instant::now();
        cx.update(|cx| editor.update(cx, |ed, cx| ed.select_match(Direction::Next, cx)));
        frame(&mut cx);
        steps.push(start.elapsed());
        cx.run_until_parked();
    }
    FindCosts { keys, cold: landed[0], warm, steps, label }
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
        assert!(body.ends_with("Done for now. 日本"), "{}", &body[body.len().saturating_sub(200)..]);
        assert!(body.contains("- cut the browser extension\n- keep the edit log  today\n"), "{}", &body[body.len().saturating_sub(300)..]);
    };
    // `FRAME_BENCH_ONLY=math,table` runs those groups only (page, list, table, code, images, math, focus).
    let only = std::env::var("FRAME_BENCH_ONLY").ok();
    let on = |group: &str| only.as_deref().is_none_or(|o| o.split(',').any(|g| g == group));
    // D21: ≤ 2 ms p99 at 25 KB, ≤ 4 ms p99 at 1 MB, ≤ 50 ms to the first frame of 1 MB. A composition update is a
    // keystroke and has the keystroke's budget (row 118).
    for (label, bytes, p99_budget, first_budget) in [("25kb", 25 * 1024, 2.0, None), ("1mb", 1024 * 1024, 4.0, Some(50.0))].into_iter().filter(|_| on("page")) {
        let (first, mut frames, mut composing) = run(&document(bytes), 0, &session(), None, None, page_check);
        report(&format!("first_render_{label}"), first, first_budget);
        report(&format!("keystroke_frame_p50_{label}"), pct(&mut frames, 0.5), None);
        report(&format!("keystroke_frame_p99_{label}"), pct(&mut frames, 0.99), Some(p99_budget));
        report(&format!("keystroke_frame_worst_{label}"), *frames.last().expect("frames"), None);
        report(&format!("composition_frame_p50_{label}"), pct(&mut composing, 0.5), None);
        report(&format!("composition_frame_worst_{label}"), *composing.last().expect("composition frames"), Some(p99_budget));
    }
    // Typing in the middle of one long list, which is one block. A keystroke reparses the whole list (D7, Lezer's
    // rule: a list continues across blank lines), budgeted at 150 KB (`parse_list_150kb_keystroke_p99_us`); the
    // 1 MB list is reported to watch that linear cost, not budgeted.
    for (label, bytes, p99_budget) in [("150kb_list", 150 * 1024, Some(4.0)), ("1mb_list", 1024 * 1024, None)].into_iter().filter(|_| on("list")) {
        let list = long_list(bytes);
        let middle = list[..list.len() / 2].rfind(" words").expect("an item") + " words".len();
        let (first, mut frames, _) = run(&list, middle, &list_session(), None, None, |body| assert!(body.contains(" edited"), "the session typed nothing"));
        report(&format!("first_render_{label}"), first, Some(50.0));
        report(&format!("keystroke_frame_p50_{label}"), pct(&mut frames, 0.5), None);
        report(&format!("keystroke_frame_p99_{label}"), pct(&mut frames, 0.99), p99_budget);
        report(&format!("keystroke_frame_worst_{label}"), *frames.last().expect("frames"), None);
    }
    // A table in the grid (D17, `e6/tables.md` §5 B1): typing in the widest cell of a 100 × 6 table inside a 25 KB
    // page, and in the last column of a 30-column table that scrolls sideways (row 71), each on the keystroke's
    // 25 KB budget.
    if on("table") {
    let grid = table(100, 6, 3);
    let page = document(12 * 1024);
    let text = format!("{page}{grid}\n{page}");
    let caret = text.find("row 50: a longer note").expect("the row") + "row 50: a longer note".len();
    let (first, mut frames, _) = run(&text, caret, &cell_session(), None, None, |body| assert!(body.contains("cell edited"), "the session typed nothing"));
    report("first_render_table_25kb", first, None);
    report("keystroke_frame_p50_table_25kb", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_table_25kb", pct(&mut frames, 0.99), Some(2.0));
    report("keystroke_frame_worst_table_25kb", *frames.last().expect("frames"), None);
    let wide = table(20, 30, 29);
    let caret = wide.find("row 10: a longer note").expect("the row") + "row 10: a longer note".len();
    let (first, mut frames, _) = run(&wide, caret, &cell_session(), None, None, |body| assert!(body.contains("cell edited"), "the session typed nothing"));
    report("first_render_table_30col", first, None);
    report("keystroke_frame_p50_table_30col", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_table_30col", pct(&mut frames, 0.99), Some(2.0));
    report("keystroke_frame_worst_table_30col", *frames.last().expect("frames"), None);
    }
    // Typing in the middle of a 100 KB code block with a highlighter on (D17): each keystroke maps the block's
    // classes through the edit and sends its text off the UI thread; a result reshapes the lines whose classes
    // changed in the next frame. One block, so held to the long list's budget.
    if on("code") {
    let code = code_block(100 * 1024);
    let caret = code[..code.len() / 2].rfind(".sum").expect("a line");
    let (first, mut frames, _) = run(&code, caret, &code_session(), Some(Arc::new(Words)), None, |body| assert!(body.contains(" // edited"), "the session typed nothing"));
    report("first_render_code_100kb", first, Some(50.0));
    report("keystroke_frame_p50_code_100kb", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_code_100kb", pct(&mut frames, 0.99), Some(4.0));
    report("keystroke_frame_worst_code_100kb", *frames.last().expect("frames"), None);
    // The same without a highlighter: what highlighting adds to a keystroke.
    let (_, mut frames, _) = run(&code, caret, &code_session(), None, None, |body| assert!(body.contains(" // edited"), "the session typed nothing"));
    report("keystroke_frame_p50_code_100kb_plain", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_code_100kb_plain", pct(&mut frames, 0.99), Some(4.0));
    }
    // A page of 85 images (row 100, `e6/code-images.md` §2.5): pile's Retina screenshot fixtures, each in a row
    // under its line. The first frame lays them out at estimated sizes and asks for them off the UI thread, within
    // D21's open budget; typing between them, with their sizes and pixels landing, on the keystroke's.
    if on("images") {
    let shots = ["screenshot-144.png", "screenshot-72.png", "screenshot-144.jpg"];
    let page: String = (0..85).map(|i| format!("Shot {i} of the day, with a note about what it shows.\n![]({})\n\n", shots[i % 3])).collect();
    let caret = page.find("Shot 42 of the day").expect("the line") + "Shot 42".len();
    let images: Arc<dyn ImageSource> = Arc::new(fixture_images::FixtureImages::new());
    let (first, mut frames, _) = run(&page, caret, &list_session(), None, Some(images), |body| assert!(body.contains(" edited"), "the session typed nothing"));
    report("first_render_images_85", first, Some(50.0));
    report("keystroke_frame_p50_images_85", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_images_85", pct(&mut frames, 0.99), Some(2.0));
    report("keystroke_frame_worst_images_85", *frames.last().expect("frames"), None);
    }
    // Sahil's 228 formulas, one per paragraph (row 92, `e6/code-images.md` §3.2): typing in a note between them, and
    // moving across their lines (each revealing its source and hiding it again), on the keystroke's budget; then
    // typing inside a formula, its renders landing from the background executor between keystrokes.
    if on("math") {
    let formulas = include_str!("../tests/fixtures/math.md");
    let middle = formulas[..formulas.len() / 2].rfind("\n\n").expect("a paragraph break") + 2;
    let page = format!("{}A note between the formulas.\n\n{}", &formulas[..middle], &formulas[middle..]);
    let caret = page.find("A note between").expect("the note") + "A note".len();
    let (first, mut frames, _) = run(&page, caret, &list_session(), None, None, |body| assert!(body.contains(" edited"), "the session typed nothing"));
    report("first_render_math_228", first, Some(50.0));
    report("keystroke_frame_p50_math_228", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_math_228", pct(&mut frames, 0.99), Some(2.0));
    report("keystroke_frame_worst_math_228", *frames.last().expect("frames"), None);
    let caret = page.find("\\ell (\\theta").expect("a formula") + "\\ell".len();
    let session: Vec<Event> = chars(" + x_1 + x_2").collect();
    let (_, mut frames, _) = run(&page, caret, &session, None, None, |body| assert!(body.contains(" + x_1 + x_2"), "the session typed nothing"));
    report("keystroke_frame_p50_math_228_in_formula", pct(&mut frames, 0.5), None);
    report("keystroke_frame_p99_math_228_in_formula", pct(&mut frames, 0.99), Some(2.0));
    }
    // Focus mode (D25, `e7/modes-find.md` §1.6): the page session with the veil painted, each frame cutting it around
    // the caret's block, on the keystroke's budgets; then, with typewriter mode too, ↓ through the middle of the
    // 1 MB document, every frame scrolling a row with the veil on, on D21's scroll budget (4 ms).
    if on("focus") {
        let focus = ViewConfig { focus: true, ..ViewConfig::default() };
        for (label, bytes, p99_budget) in [("25kb", 25 * 1024, 2.0), ("1mb", 1024 * 1024, 4.0)] {
            let (_, mut frames, _) = run_with(focus.clone(), &document(bytes), 0, &session(), None, None, page_check);
            report(&format!("keystroke_frame_p50_{label}_focus"), pct(&mut frames, 0.5), None);
            report(&format!("keystroke_frame_p99_{label}_focus"), pct(&mut frames, 0.99), Some(p99_budget));
        }
        let text = document(1024 * 1024);
        let middle = text[..text.len() / 2].rfind("Morning pages").expect("a paragraph");
        let downs: Vec<Event> = std::iter::repeat_n(Event::Key("down"), 120).collect();
        let both = ViewConfig { focus: true, typewriter: true, ..ViewConfig::default() };
        let (_, mut frames, _) = run_with(both, &text, middle, &downs, None, None, |_| {});
        report("scroll_frame_p50_1mb_focus_typewriter", pct(&mut frames, 0.5), None);
        report("scroll_frame_p99_1mb_focus_typewriter", pct(&mut frames, 0.99), Some(4.0));
    }
    // The find bar (`e7/modes-find.md` §3.6, row 114) on 1 MB and 5 MB: each query key's UI-thread share on the
    // keystroke's budget at 1 MB (the search runs in the background, so the page's size mustn't show here); the
    // search itself, cold and over the cached search text, reported; ⌘G through thousands of painted matches on
    // the scroll budget.
    if on("find") {
        for (label, bytes) in [("1mb", 1024 * 1024), ("5mb", 5 * 1024 * 1024)] {
            let mut costs = find_bench(&document(bytes));
            println!(r#"{{"bench":"find_count_e_{label}","value":"{}"}}"#, costs.label);
            report(&format!("find_key_frame_p50_{label}"), pct(&mut costs.keys, 0.5), None);
            report(&format!("find_key_frame_worst_{label}"), *costs.keys.last().expect("keys"), Some(4.0));
            report(&format!("find_search_cold_{label}"), costs.cold, None);
            report(&format!("find_search_warm_{label}"), costs.warm, None);
            report(&format!("find_step_frame_p50_{label}"), pct(&mut costs.steps, 0.5), None);
            report(&format!("find_step_frame_p99_{label}"), pct(&mut costs.steps, 0.99), Some(4.0));
        }
    }
    std::process::exit(i32::from(failed));
}
