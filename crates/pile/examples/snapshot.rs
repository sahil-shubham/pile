//! Renders the real pile window headlessly with Metal and writes a PNG, for looking at the UI
//! without a display or Screen Recording permission.
//!
//! cargo run -p pile --example snapshot -- out.png [text to type]
//!
//! Uses a throwaway pile folder unless PILE_DIR is set. `PILE_SNAPSHOT_ASK="question"` also starts a
//! thread (⌘L, type, ⌘↩) with a fake model and shows its card. `PILE_SNAPSHOT_KEYS="cmd-p g u i"`
//! presses keys (space-separated, gpui syntax) before the screenshot. `PILE_SNAPSHOT_SCROLL=130`
//! then scrolls the page down that many points with the wheel. `PILE_SNAPSHOT_MENU=12` opens the
//! right-click menu on the page's 12th byte, after the keys. `PILE_SNAPSHOT_VIM=1` turns Vim keys
//! on (with no Vim config read), so the keys go to pile's Vim first; give the page's text with
//! `PILE_SNAPSHOT_OPEN` then, as typed text would be Vim's commands.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, AssetSource, HeadlessAppContext, InputEvent, Result, SharedString, WindowBounds,
    WindowOptions, px, size,
};
use pile::pad::Pad;
use pile_core::PileDir;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("usage: snapshot <out.png> [text]");
    let text: Vec<String> = args.collect();

    let scratch = tempfile::tempdir().unwrap();
    let pile = PileDir::from_env()
        .ok()
        .filter(|_| std::env::var_os("PILE_DIR").is_some())
        .unwrap_or_else(|| PileDir::new(scratch.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E"));
    pile.ensure().unwrap();
    let question = std::env::var("PILE_SNAPSHOT_ASK").ok();
    let _model = question.as_ref().map(|_| {
        let model = pile_agent::fake::FakeModel::start(vec![
            pile_agent::fake::Reply::Tool {
                name: "search",
                arguments: serde_json::json!({"query": "apples"}),
            },
            pile_agent::fake::Reply::Text(vec![
                "You wrote about the market twice:\n\n",
                "- **pears** in the morning\n- *apples* later, with `figs`\n\n",
                "Nothing else mentions fruit.",
            ]),
        ]);
        let agent = pile::settings::AgentSettings {
            base_url: model.url.clone(),
            model: "fake-model".into(),
        };
        let settings = pile::settings::Settings {
            agent: Some(agent),
            ..Default::default()
        };
        settings.save(&pile).unwrap();
        model
    });

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(pile::init);
    cx.update(|cx| pile::windows::init(pile.clone(), cx));
    if std::env::var_os("PILE_SNAPSHOT_VIM").is_some() {
        cx.update(|cx| cx.set_global(pile::VimKeys(true)));
    }
    let (handle, pad) = cx
        .update(|cx| {
            let mut options = pile::window_options(true, cx);
            // PILE_SNAPSHOT_SIZE=WxH, in points (default 900x640).
            let (w, h) = std::env::var("PILE_SNAPSHOT_SIZE")
                .ok()
                .and_then(|s| {
                    let (w, h) = s.split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                })
                .unwrap_or((900., 640.));
            options.window_bounds = Some(WindowBounds::Windowed(gpui_kit::Bounds {
                origin: Default::default(),
                size: size(px(w), px(h)),
            }));
            options.show = false;
            // PILE_SNAPSHOT_OPEN=path shows that file instead of today's page.
            let open = std::env::var_os("PILE_SNAPSHOT_OPEN").map(std::path::PathBuf::from);
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| match open {
                    Some(path) => {
                        let path = path.canonicalize().unwrap_or(path);
                        let root = path.parent().unwrap().to_path_buf();
                        let shown = Some(pile::pad::Shown::File(path));
                        Pad::new(pile.clone(), root, shown, window, cx)
                    }
                    None => Pad::today(pile.clone(), window, cx),
                })
            })
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if !text.is_empty() {
            window.input(&text.join(" ").replace("\\n", "\n"), cx);
        }
    })
    .unwrap();
    // Let the autosave run. The headless app runs on a simulated clock: start the spawned work
    // first, then step time forward.
    cx.run_until_parked();
    for _ in 0..8 {
        cx.advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        cx.update(|cx| pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
    }
    if let Some(question) = &question {
        // One step at a time: focus moves into the card between them.
        type Step<'a> = &'a dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App);
        let steps: [Step; 3] = [
            &|window, cx| window.dispatch_action(Box::new(pile::AskAbout), cx),
            &|window, cx| window.input(question, cx),
            &|window, cx| window.dispatch_action(Box::new(pile::SendQuestion), cx),
        ];
        for step in steps {
            cx.update_window(handle, |_, window, cx| step(window, cx))
                .unwrap();
            cx.run_until_parked();
        }
        if let Some(note) = cx.update(|cx| pad.read(cx).thread_card().cloned()) {
            cx.update(|cx| note.read(cx).settle_thread());
        }
        for _ in 0..4 {
            cx.advance_clock(std::time::Duration::from_millis(50));
            cx.run_until_parked();
        }
    }
    for key in std::env::var("PILE_SNAPSHOT_KEYS")
        .unwrap_or_default()
        .split_whitespace()
    {
        let keystroke = gpui_kit::Keystroke::parse(key).expect("a keystroke like cmd-p or a");
        cx.update_window(handle, |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
        .unwrap();
        for _ in 0..3 {
            cx.advance_clock(std::time::Duration::from_millis(50));
            cx.run_until_parked();
        }
    }
    if let Some(dy) = std::env::var("PILE_SNAPSHOT_SCROLL")
        .ok()
        .and_then(|d| d.parse::<f32>().ok())
    {
        let at = cx.update(|cx| pad.read(cx).view_bounds(cx).center());
        cx.update_window(handle, |_, window, cx| {
            let wheel = gpui_kit::ScrollWheelEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-dy))),
                ..Default::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    if let Some(offset) = std::env::var("PILE_SNAPSHOT_MENU")
        .ok()
        .and_then(|o| o.parse::<usize>().ok())
    {
        cx.update(|cx| {
            let at = pad.read(cx).bounds_at(offset, cx).expect("laid out");
            let at = gpui_kit::point(at.left() + px(2.), at.bottom());
            pad.update(cx, |pad, cx| pad.open_context_menu(at, cx));
        });
        cx.run_until_parked();
    }
    // Stand still long enough for the caret's line to show its age.
    // PILE_SNAPSHOT_SETTINGS=1: the Settings window instead (sync not connected, no Cloudflare
    // client, the agent's zero-retention list a small fixture, so nothing goes over the network).
    // PILE_SNAPSHOT_SHORTCUTS=1: the Keyboard Shortcuts window. PILE_SNAPSHOT_HEIGHT=1400 makes
    // either that tall, to see all of it.
    let settings = std::env::var_os("PILE_SNAPSHOT_SETTINGS").is_some();
    let shortcuts = std::env::var_os("PILE_SNAPSHOT_SHORTCUTS").is_some();
    let tall = std::env::var("PILE_SNAPSHOT_HEIGHT")
        .ok()
        .and_then(|h| h.parse::<f32>().ok());
    // As the app opens it, or that tall, with the same title bar.
    let options = |width: f32, height: f32, title: &str, cx: &mut gpui_kit::App| WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(width), px(height)), cx)),
        titlebar: Some(pile::windows::titlebar_options(title, cx)),
        ..Default::default()
    };
    let mut tall_window = None;
    if settings {
        cx.update(|cx| {
            pile::sync::init(Some("Mac".into()), Arc::new(pile::sync::InMemory::default()), cx);
            let zdr = br#"{"data": [{"model_id": "anthropic/claude-sonnet-4.5", "supported_parameters": ["tools"]}]}"#;
            pile::agent::set_retention(pile_agent::zdr::ZeroRetention::parse(zdr).unwrap(), cx);
            cx.set_global(pile::settings_page::CloudflareClient(None));
            match tall {
                Some(height) => {
                    let pile = pile.clone();
                    let opened = gpui_kit::open_window(options(560., height, "Settings", cx), cx, |window, cx| {
                        cx.new(|cx| pile::settings_page::SettingsPage::new(pile, window, cx))
                    });
                    tall_window = Some(opened.unwrap().0);
                }
                None => pile::settings_page::open(cx),
            }
        });
    } else if shortcuts {
        cx.update(|cx| match tall {
            Some(height) => {
                let opened = gpui_kit::open_window(
                    options(520., height, "Keyboard Shortcuts", cx),
                    cx,
                    |window, cx| cx.new(|cx| pile::shortcuts::Shortcuts::new(window, cx)),
                );
                tall_window = Some(opened.unwrap().0);
            }
            None => pile::shortcuts::open(cx),
        });
    }
    for _ in 0..12 {
        cx.advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    let handle = if let Some(window) = tall_window {
        window
    } else if settings {
        cx.update(|cx| pile::settings_page::window(cx)).unwrap().0
    } else if shortcuts {
        cx.update(|cx| pile::shortcuts::window(cx)).unwrap().0
    } else {
        handle
    };
    // The window reports the system appearance when it opens; override it afterwards.
    if std::env::var("PILE_APPEARANCE").as_deref() == Ok("dark") {
        cx.update(|cx| pile::style::set(pile::style::Appearance::Dark, cx));
        cx.update(|cx| cx.refresh_windows());
    }
    let state = cx.update(|cx| format!("{:?}", pad.read(cx).save_state()));
    println!("save state: {state}");
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let top = cx.update(|cx| pad.read(cx).scroll_top(cx));
    println!("scroll top: {top:?}");
    let image = cx.capture_screenshot(handle).unwrap();
    image.save(&out).unwrap();
    println!("{out}: {}x{}", image.width(), image.height());
}
