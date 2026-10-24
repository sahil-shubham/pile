//! Rendering (rows 90, 94), the cache (one render per formula, the last good one kept on an error: rows 91, 92), and
//! every formula in Sahil's notes.

use std::time::Instant;

use pile_markdown::decoration::BlockDecorations;
use pile_markdown::syntax::Syntax;
use pile_markdown::text::Text;

use super::*;

fn request(tex: &str, display: bool) -> MathRequest {
    MathRequest { tex: tex.to_owned().into(), display, font_size: px(16.), scale: 2., color: gpui::black(), private: false }
}

/// The formulas of a document as the editor gets them: (TeX, display).
fn formulas_of(doc: &str) -> Vec<(String, bool)> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .flat_map(|(start, block)| {
            BlockDecorations::for_block(&text, start, block).math().map(|(_, m)| (m.tex.clone(), m.display)).collect::<Vec<_>>()
        })
        .collect()
}

/// The image's (width, height) in device pixels, and its pixels' alpha.
fn pixels(formula: &Formula) -> (u32, u32, Vec<u8>) {
    let image = &formula.image;
    let size = image.size(0);
    let bytes = image.as_bytes(0).unwrap();
    (size.width.0 as u32, size.height.0 as u32, bytes.as_chunks::<4>().0.iter().map(|p| p[3]).collect())
}

/// The rows of the image that hold some ink.
fn inked_rows(formula: &Formula) -> Vec<u32> {
    let (width, height, alpha) = pixels(formula);
    (0..height).filter(|&y| (0..width).any(|x| alpha[(y * width + x) as usize] > 64)).collect()
}

/// Runs of consecutive inked rows separated by at least `gap` blank ones.
fn ink_bands(formula: &Formula, gap: u32) -> usize {
    let rows = inked_rows(formula);
    1 + rows.windows(2).filter(|w| w[1] - w[0] > gap).count()
}

#[test]
fn a_formula_renders_at_the_windows_scale_in_the_texts_colour() {
    let red = gpui::hsla(0., 1., 0.5, 1.);
    let formula = render(&MathRequest { color: red, ..request("\\frac{a}{b}", false) }).unwrap();
    let (width, height, alpha) = pixels(&formula);
    assert_eq!((px(width as f32 / 2.), px(height as f32 / 2.)), (formula.size.width, formula.size.height), "2× pixels");
    assert!(formula.size.height > px(16.), "a fraction is taller than its em: {:?}", formula.size);
    assert!(formula.ascent > px(PAD) && formula.ascent < formula.size.height);
    assert!(alpha.contains(&0) && alpha.contains(&255), "ink on a transparent background");
    // Fully inked pixels are the colour asked for, in GPUI's BGRA.
    let bytes = formula.image.as_bytes(0).unwrap();
    let inked = bytes.as_chunks::<4>().0.iter().find(|p| p[3] == 255).unwrap();
    assert_eq!(&inked[..3], [0, 0, 255], "BGRA red");
    // At 1× the same formula has half the pixels each way, and the same size.
    let one = render(&MathRequest { scale: 1., ..request("\\frac{a}{b}", false) }).unwrap();
    assert!((one.size.width - formula.size.width).abs() <= px(1.));
}

#[test]
fn display_style_sets_big_operators_large() {
    let inline = render(&request("\\sum_{i=1}^n i", false)).unwrap();
    let display = render(&request("\\sum_{i=1}^n i", true)).unwrap();
    assert!(display.size.height > inline.size.height, "{:?} vs {:?}", display.size, inline.size);
}

#[test]
fn a_double_backslash_in_display_math_draws_two_lines() {
    // Row 90: `$$\na \\ b\n$$` reaches the renderer unchanged and breaks the line there.
    let tex = formulas_of("$$\na \\\\ b\n$$");
    assert_eq!(tex, [("\na \\\\ b\n".to_string(), true)]);
    let two = render(&request(&tex[0].0, true)).unwrap();
    let one = render(&request("a b", true)).unwrap();
    assert_eq!(ink_bands(&one, 2), 1);
    assert_eq!(ink_bands(&two, 2), 2, "two lines of ink");
    assert!(two.size.height > one.size.height * 1.8);
}

#[test]
fn a_math_block_renders_like_display_math() {
    // Row 94: ```` ```math ```` is a display formula.
    let tex = formulas_of("```math\n\\int_0^1 x\\,dx\n```\n");
    assert_eq!(tex, [("\\int_0^1 x\\,dx\n".to_string(), true)]);
    let block = render(&request(&tex[0].0, true)).unwrap();
    let dollars = render(&request(&formulas_of("$$\\int_0^1 x\\,dx$$")[0].0, true)).unwrap();
    assert_eq!(block.size, dollars.size);
}

#[test]
fn tex_that_doesnt_render_is_an_error_not_a_panic() {
    for tex in ["\\frac{a", "\\nosuchcommand", "}", "\\begin{matrix}", "a^^b"] {
        assert!(render(&request(tex, false)).is_err(), "{tex:?}");
    }
    assert!(render(&MathRequest { scale: 0., ..request("x", false) }).is_err());
    assert!(render(&MathRequest { font_size: px(f32::NAN), ..request("x", false) }).is_err());
}

fn slot(at: usize) -> MathSlot {
    MathSlot { block: BlockId(1), at }
}

/// Renders what `formulas` queued, as the background executor would, and lands it.
fn land(formulas: &mut Formulas) -> usize {
    let queued = std::mem::take(&mut formulas.queue);
    for (key, request) in &queued {
        formulas.landed(key.clone(), render(request).map(Arc::new));
    }
    queued.len()
}

#[test]
fn the_same_formula_renders_once_wherever_it_is() {
    let mut formulas = Formulas::default();
    let x = request("x^2", false);
    assert!(formulas.get(slot(0), &x).formula.is_none(), "nothing until it renders: the source shows");
    assert!(formulas.get(slot(1), &x).formula.is_none());
    assert_eq!(land(&mut formulas), 1, "one render for both");
    let (a, b) = (formulas.get(slot(0), &x), formulas.get(slot(1), &x));
    assert!(a.current && b.current && Arc::ptr_eq(a.formula.as_ref().unwrap(), b.formula.as_ref().unwrap()));
    // Asking again renders nothing; another size or style is another render.
    formulas.get(slot(0), &x);
    assert_eq!(land(&mut formulas), 0);
    formulas.get(slot(0), &MathRequest { font_size: px(20.), ..x.clone() });
    formulas.get(slot(0), &MathRequest { display: true, ..x.clone() });
    assert_eq!(land(&mut formulas), 2);
    assert!(formulas.is_idle());
}

#[test]
fn an_error_keeps_the_last_good_render() {
    // Row 91: typing a formula through a state that doesn't render keeps the last render that did.
    let mut formulas = Formulas::default();
    let good = request("\\frac{1}{2}", false);
    formulas.get(slot(0), &good);
    land(&mut formulas);
    let shown = formulas.get(slot(0), &good).formula.unwrap();

    let typing = request("\\frac{1}{2", false);
    let waiting = formulas.get(slot(0), &typing);
    assert!(!waiting.current && waiting.error.is_none() && Arc::ptr_eq(waiting.formula.as_ref().unwrap(), &shown), "while it renders");
    land(&mut formulas);
    let failed = formulas.get(slot(0), &typing);
    assert!(!failed.current && failed.error.is_some(), "{failed:?}");
    assert!(Arc::ptr_eq(failed.formula.as_ref().unwrap(), &shown), "the last good render, with the error");
    // Another slot that never rendered has nothing to show but the error.
    let fresh = formulas.get(slot(1), &typing);
    assert!(fresh.formula.is_none() && fresh.error.is_some());

    // Fixed, the new render replaces it; a slot whose block is gone forgets its render.
    let fixed = request("\\frac{1}{3}", false);
    formulas.get(slot(0), &fixed);
    land(&mut formulas);
    let now = formulas.get(slot(0), &fixed);
    assert!(now.current && !Arc::ptr_eq(now.formula.as_ref().unwrap(), &shown));
    formulas.retain_blocks(|_| false);
    assert!(formulas.get(slot(0), &typing).formula.is_none());
}

#[test]
fn a_slot_follows_its_formula_through_edits_and_a_new_document_has_none() {
    use pile_markdown::{ChangeSet, Edit};
    let mut formulas = Formulas::default();
    let secret = request("\\text{secret}", false);
    formulas.get(slot(10), &secret);
    land(&mut formulas);
    let shown = formulas.get(slot(10), &secret).formula.unwrap();
    // A formula that doesn't render typed where it starts: the new one has no last good render; the old one moved.
    let typed = "$\\nosuch$ ";
    formulas.map(ChangeSet::of([Edit::insert(10, typed)], 40).desc());
    let bad = request("\\nosuch", false);
    formulas.get(slot(10), &bad);
    land(&mut formulas);
    let new = formulas.get(slot(10), &bad);
    assert!(new.formula.is_none() && new.error.is_some(), "never the other formula's render: {new:?}");
    let at = 10 + typed.len();
    let moved = formulas.get(slot(at), &request("\\text{secret}\\,", false));
    assert!(Arc::ptr_eq(moved.formula.as_ref().unwrap(), &shown), "its own last good render, where it is now");
    // Its opening `$` deleted: no formula starts there any more.
    formulas.map(ChangeSet::of([Edit::delete(at..at + 1)], 40 + typed.len()).desc());
    assert!(formulas.last_good.is_empty());
    // Another document: its block ids say nothing of the old one's.
    formulas.get(slot(0), &secret);
    formulas.forget_slots();
    assert!(formulas.get(slot(0), &request("\\text{other}", false)).formula.is_none());
    assert!(formulas.last_good.is_empty());
}

#[test]
fn a_private_render_is_a_mosaic_of_the_same_size() {
    let real = render(&request("\\text{Project Falcon} + \\frac{a}{b}", false)).unwrap();
    let mosaic = render(&MathRequest { private: true, ..request("\\text{Project Falcon} + \\frac{a}{b}", false) }).unwrap();
    assert!(!real.private && mosaic.private);
    assert_eq!((mosaic.size, mosaic.ascent), (real.size, real.ascent), "laid out exactly as the formula");
    let (width, height, _) = pixels(&mosaic);
    let bytes = mosaic.image.as_bytes(0).unwrap();
    let at = |x: u32, y: u32| &bytes[((y * width + x) * 4) as usize..][..4];
    // Cells a third of an em square (16 px at 2×: 11 device pixels), each one colour: no shape survives.
    let cell = 11;
    for y in 0..height {
        for x in 0..width {
            assert_eq!(at(x, y), at(x - x % cell, y - y % cell), "({x}, {y})");
        }
    }
    assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "the ink is still there");
    // Kept apart from the real render.
    assert_ne!(request("x", false).key(), MathRequest { private: true, ..request("x", false) }.key());
}

#[test]
fn renders_over_the_budget_go_but_never_ones_on_screen() {
    let mut formulas = Formulas::default();
    formulas.begin_frame();
    let shown: Vec<MathRequest> = (0..4).map(|i| request(&format!("x_{i}"), false)).collect();
    for (i, r) in shown.iter().enumerate() {
        formulas.get(slot(i), r);
    }
    land(&mut formulas);
    let held: usize = formulas.bytes;
    assert!(held > 0);
    // A next frame of other formulas, past the entry cap: the old ones go, their pixels handed back.
    formulas.begin_frame();
    formulas.forget_slots();
    for i in 0..KEEP {
        formulas.get(slot(i), &MathRequest { tex: format!("y_{{{i}}}").into(), ..request("", false) });
    }
    let queued = std::mem::take(&mut formulas.queue);
    for (key, _) in &queued {
        // Errors weigh nothing but count: stand-ins for many renders.
        formulas.landed(key.clone(), Err("stand-in".into()));
    }
    assert!(formulas.done.len() <= KEEP);
    assert_eq!(formulas.bytes, 0, "the four renders went");
    assert_eq!(formulas.evicted.len(), 4, "and their pixels are handed back to free");
    // A render landing for nothing asked (superseded) is handed back at once.
    assert!(!formulas.landed(request("z", false).key(), render(&request("z", false)).map(Arc::new)));
    assert_eq!(formulas.evicted.len(), 5);
}

/// Every formula in Sahil's notes (`tests/fixtures/math.md`, 228 of them), through the parse and RaTeX.
#[test]
fn every_formula_in_sahils_notes_renders() {
    let doc = include_str!("../../tests/fixtures/math.md");
    let all = formulas_of(doc);
    assert_eq!(all.len(), 228);
    // Warm the fonts as a first render would.
    render(&request("x", false)).unwrap();
    let mut times = Vec::new();
    for (tex, display) in &all {
        let start = Instant::now();
        let formula = render(&request(tex, *display));
        times.push(start.elapsed().as_secs_f64() * 1e3);
        let formula = formula.unwrap_or_else(|e| panic!("{tex:?}: {e}"));
        assert!(!inked_rows(&formula).is_empty(), "{tex:?} drew nothing");
    }
    times.sort_by(f64::total_cmp);
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    eprintln!("{} formulas: p50 {:.3} ms, p90 {:.3}, p99 {:.3}, max {:.3}", times.len(), at(0.5), at(0.9), at(0.99), at(1.));
}

#[cfg(target_os = "macos")]
mod flows {
    use std::borrow::Cow;

    use gpui::{AnyWindowHandle, AppContext, AssetSource, Entity, HeadlessAppContext, IntoElement, Render, div};

    use super::*;

    struct Host {
        formulas: Formulas,
        landed: usize,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct NoAssets;

    impl AssetSource for NoAssets {
        fn load(&self, _: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
            Ok(None)
        }

        fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn formulas_render_off_the_ui_thread_and_a_page_renders_each_once() {
        let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_apple::AppleTextSystem::new()), Arc::new(NoAssets), || Ok(None));
        let mut host = None;
        let window: AnyWindowHandle = cx
            .open_window(size(px(400.), px(300.)), |_, cx| {
                let h = cx.new(|_| Host { formulas: Formulas::default(), landed: 0 });
                host = Some(h.clone());
                h
            })
            .unwrap()
            .into();
        let host: Entity<Host> = host.unwrap();
        let page = formulas_of(include_str!("../../tests/fixtures/math.md"));
        let unique: HashSet<&(String, bool)> = page.iter().collect();
        let ask = |host: &mut Host, cx: &mut Context<Host>| {
            let mut shown = 0;
            for (i, (tex, display)) in page.iter().enumerate() {
                shown += usize::from(host.formulas.get(slot(i), &request(tex, *display)).current);
            }
            host.formulas.request(cx, |host| &mut host.formulas, |host, cx| {
                host.landed += 1;
                cx.notify();
            });
            shown
        };
        let first = cx.update_window(window, |_, _, cx| host.update(cx, |host, cx| ask(host, cx))).unwrap();
        assert_eq!(first, 0, "layout only queues: nothing renders in the frame");
        assert!(!host.read_with(&cx, |host, _| host.formulas.is_idle()));
        cx.run_until_parked();
        assert_eq!(host.read_with(&cx, |host, _| host.landed), unique.len(), "each formula once");
        // The next frame (a keystroke elsewhere) shows every formula and renders nothing.
        let second = cx.update_window(window, |_, _, cx| host.update(cx, |host, cx| ask(host, cx))).unwrap();
        assert_eq!(second, page.len());
        cx.run_until_parked();
        assert_eq!(host.read_with(&cx, |host, _| host.landed), unique.len());
        assert!(host.read_with(&cx, |host, _| host.formulas.is_idle()));
    }
}
