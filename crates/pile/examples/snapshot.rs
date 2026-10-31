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
//! `PILE_SNAPSHOT_OPEN` then, as typed text would be Vim's commands. `PILE_SNAPSHOT_PHONE=1` lays
//! pile out as on the iPhone (touch mode, 390x844 unless sized). The window is in front, as the
//! one you type in is; `PILE_SNAPSHOT_BEHIND=1` puts another window in front of it at the end.
//! `PILE_SNAPSHOT_POINTER=450,20` moves the pointer there (points from the window's top left)
//! before the screenshot, for what changes under it (the week strip, the back and forward
//! buttons); `PILE_SNAPSHOT_POINTER_MS=75` takes the picture that long after (default 400, past
//! any fade). `PILE_SNAPSHOT_SHARE=1` opens File → Share… on the note shown (`tick`: its first linked
//! note it links to; `publish`: ticked and shared, the address printed). `PILE_SNAPSHOT_IDLE=1` stands
//! still past the page's idle time before the picture, so the caret's line shows its age.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, AssetSource, HeadlessAppContext, InputEvent, Result, SharedString, WindowBounds,
    px, size,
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
    let phone = std::env::var_os("PILE_SNAPSHOT_PHONE").is_some();
    if phone {
        cx.update(pile::touch::enable);
    }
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
                .unwrap_or(if phone { (390., 844.) } else { (900., 640.) });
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
    // In front, as the window being typed in is (only that one shows the caret).
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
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
    // PILE_SNAPSHOT_SHARE=1: File → Share… on the note shown, its sheet over the page. `tick` also ticks the first
    // note it links to; `publish` ticks it and shares (the pages go to the pile's `.pile/shares/` unless it syncs
    // through a server), and the picture is the sheet as it is after.
    if let Ok(share) = std::env::var("PILE_SNAPSHOT_SHARE") {
        cx.update_window(handle, |_, window, cx| window.dispatch_action(Box::new(pile::ShareNote), cx))
            .unwrap();
        let settle = |cx: &mut HeadlessAppContext, steps: usize| {
            for _ in 0..steps {
                cx.advance_clock(std::time::Duration::from_millis(100));
                cx.run_until_parked();
            }
        };
        settle(&mut cx, 10);
        let sheet = cx
            .update(|cx| pad.read(cx).share_sheet().cloned())
            .expect("File → Share… opens the share sheet on a note");
        if matches!(share.as_str(), "tick" | "publish") {
            cx.update(|cx| sheet.update(cx, |sheet, cx| sheet.toggle_linked(0, cx)));
        }
        if share == "publish" {
            cx.update(|cx| sheet.update(cx, |sheet, cx| sheet.share(cx)));
            settle(&mut cx, 30);
            if let Some(url) = cx.update(|cx| sheet.read(cx).url().map(str::to_owned)) {
                eprintln!("shared: {url}");
            }
        }
    }
    // Stand still long enough for the caret's line to show its age.
    // PILE_SNAPSHOT_SETTINGS=<state>: Settings instead (the sheet over the page with
    // PILE_SNAPSHOT_PHONE), with no Cloudflare client and the agent's zero-retention list a small
    // fixture, so nothing goes over the network; the scratch pile only, its connection and key
    // in memory, never the Keychain. The state: `1` or `start` (not syncing), `join` (Join from
    // another device chosen), `s3` (Another S3 bucket… chosen), `asks` (What will Cloudflare ask
    // for? chosen), `waiting` (signing in with Cloudflare, waiting for the browser), `connected`
    // (syncing through a folder bucket with two devices, snapshots to a folder, the agent set
    // up), `kit` (connected, the recovery kit's step: its words), `kit-check` (connected, three
    // of the words asked for), `words` (connected, Show words → Show), `recover` (Recover with
    // your recovery words… chosen), `agent`
    // (the agent set up: its row), `agent-open` (its Change chosen).
    // PILE_SNAPSHOT_SHORTCUTS=1: the Keyboard Shortcuts window (`vim`: at Vim's keys, the way
    // Settings → See the keys opens it). PILE_SNAPSHOT_HEIGHT=1400 makes either that tall, to
    // see all of it.
    let settings = std::env::var("PILE_SNAPSHOT_SETTINGS").ok();
    let shortcuts = std::env::var("PILE_SNAPSHOT_SHORTCUTS").ok();
    let tall = std::env::var("PILE_SNAPSHOT_HEIGHT")
        .ok()
        .and_then(|h| h.parse::<f32>().ok());
    // As the app opens it, or that tall, with the same title bar.
    let options = |width: f32, height: f32, title: &str, cx: &mut gpui_kit::App| {
        pile::windows::window_options(title, width, height, cx)
    };
    let mut tall_window = None;
    let mut page = None;
    // pile's server for the `server…` states, kept up until the picture is taken.
    let mut _server_running = None;
    let mut joining_mac = None;
    let bucket = scratch.path().join("bucket");
    if let Some(state) = settings.as_deref() {
        let connected = matches!(state, "connected" | "kit" | "kit-check" | "words" | "move" | "moved" | "move-finish");
        let on_server = state.starts_with("server");
        let set_up = connected || on_server || matches!(state, "agent" | "agent-open");
        assert!(
            !set_up || std::env::var_os("PILE_DIR").is_none(),
            "PILE_SNAPSHOT_SETTINGS={state} sets up sync and the agent: only in a scratch pile"
        );
        let secrets = Arc::new(pile::sync::InMemory::default());
        // `server…`: a pile on pile's own server (the native one, over a scratch folder), this
        // Mac its first device, a laptop added and an old phone removed; `server-join` is the
        // phone, not syncing yet, given the Mac's code.
        if on_server {
            use pile::sync::Secrets as _;
            let running = server_pile(&scratch.path().join("server"), state == "server-update");
            if state == "server-join" {
                joining_mac = Some(running.1.clone());
            } else {
                secrets.save(&running.1).unwrap();
            }
            cx.update(|cx| cx.set_global(pile::settings_page::ServerBundleSource(Some(running.2.clone()))));
            _server_running = Some(running);
        }
        if connected {
            use pile::sync::Secrets as _;
            std::fs::create_dir_all(&bucket).unwrap();
            let minted = |token: &str, name: &str| pile_sync::connection::Connection {
                endpoint: format!("file://{}", bucket.display()),
                bucket: "pile-k3f9q2xa".into(),
                key_id: token.into(),
                key: "07".repeat(32),
                minted: Some(pile_sync::connection::Minted {
                    account: "0123456789abcdef0123456789abcdef".into(),
                    name: name.into(),
                }),
                ..Default::default()
            };
            minted("phone-token", "pile · iPhone · 2026-10-20 · p0n3")
                .claim("01JA0000000000000000000001", "iPhone", "2026-10-20")
                .unwrap();
            secrets
                .save(&minted("mac-token", "pile · Mac · 2026-10-20 · m4c0"))
                .unwrap();
            pile::settings::Settings {
                backup: Some(pile::settings::BackupSettings {
                    folder: scratch.path().join("Snapshots"),
                }),
                ..pile::settings::Settings::load(&pile)
            }
            .save(&pile)
            .unwrap();
        }
        cx.update(|cx| {
            let zdr = br#"{"data": [{"model_id": "anthropic/claude-sonnet-4.5", "supported_parameters": ["tools"]}]}"#;
            pile::agent::set_retention(pile_agent::zdr::ZeroRetention::parse(zdr).unwrap(), cx);
            // Waiting for the browser needs a client to sign in with; nothing reaches it.
            let client = (state == "waiting").then(|| pile_sync::cloudflare::Cloudflare {
                client_id: "pile".into(),
                authorize: "https://dash.cloudflare.com/oauth2/auth".into(),
                token: "https://dash.cloudflare.com/oauth2/token".into(),
                revoke: "https://dash.cloudflare.com/oauth2/revoke".into(),
                api: "https://api.cloudflare.com/client/v4".into(),
                port: 0,
                s3_endpoint: None,
                workers_dev: None,
            });
            cx.set_global(pile::settings_page::CloudflareClient(client));
            pile::agent::use_credentials(std::rc::Rc::new(pile::agent::MemoryCredentials::default()), cx);
            pile::sync::init(Some("Mac".into()), secrets, cx);
            if connected || on_server {
                pile::sync::sync_now(cx);
                let an_hour_ago = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
                cx.set_global(pile::backup::BackupStatus {
                    last: Some(an_hour_ago),
                    error: None,
                });
            }
        });
        if set_up {
            let saving = cx.update(|cx| {
                pile::agent::set(
                    &pile,
                    "anthropic/claude-sonnet-4.5",
                    Some("sk-or-v1-snapshot".into()),
                    &pile::agent::Cancel::default(),
                    cx,
                )
            });
            cx.update(|cx| cx.spawn(async move |_| saving.await.unwrap()).detach());
            cx.run_until_parked();
        }
        if phone {
            cx.update_window(handle, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.open_settings(window, cx))
            })
            .unwrap();
        } else {
            cx.update(|cx| match tall {
                Some(height) => {
                    let pile = pile.clone();
                    let (window, opened) = gpui_kit::open_window(
                        options(560., height, "Settings", cx),
                        cx,
                        |window, cx| {
                            cx.new(|cx| pile::settings_page::SettingsPage::new(pile, window, cx))
                        },
                    )
                    .unwrap();
                    tall_window = Some(window);
                    page = Some(opened);
                }
                None => pile::settings_page::open(cx),
            });
        }
    } else if let Some(at) = shortcuts.as_deref() {
        // PILE_SNAPSHOT_VIMRC="inoremap jk <Esc>": the writer's config as if ~/.vimrc said it
        // (nothing is read from disk), for the escape it maps.
        if let Ok(vimrc) = std::env::var("PILE_SNAPSHOT_VIMRC") {
            let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
            let config = pile_vim::config::Config::parse(
                pile_vim::config::Syntax::Vimscript,
                &vimrc,
                &home.join(".vimrc"),
            );
            cx.update(|cx| cx.set_global(pile::vim_config::VimConfig(Arc::new(config))));
        }
        // `vim`: at Vim's keys, as Settings → See the keys opens it; another word: at the section of
        // that title (`Insert mode`).
        let list = cx.update(|cx| match tall {
            Some(height) => {
                let (window, list) = gpui_kit::open_window(
                    options(520., height, "Keyboard Shortcuts", cx),
                    cx,
                    |window, cx| cx.new(|cx| pile::shortcuts::Shortcuts::new(window, cx)),
                )
                .unwrap();
                tall_window = Some(window);
                list
            }
            None => {
                pile::shortcuts::open(cx);
                pile::shortcuts::window(cx).unwrap().1
            }
        });
        cx.update(|cx| match at {
            "1" => {}
            "vim" => list.update(cx, pile::shortcuts::Shortcuts::show_vim),
            title => list.update(cx, |list, cx| list.show_section(title, cx)),
        });
    }
    // PILE_SNAPSHOT_FEEDBACK=<state>: Help → Send Feedback… (on the phone, Settings → Send
    // Feedback…) as it opens (`1`); written in, with the screenshot ticked on the Mac (`filled`);
    // diagnostics ticked too (`diagnostics`), read from a made-up log, fault and crash report in
    // the scratch folder, never this device's; and note names (`names`).
    if let Ok(state) = std::env::var("PILE_SNAPSHOT_FEEDBACK") {
        // A home of its own, outside the pile, as `~/Library/Logs` is.
        let home = tempfile::tempdir().unwrap();
        let sources = feedback_sources(home.path(), &pile);
        let (window, view) = if phone {
            cx.update_window(handle, |_, window, cx| pad.update(cx, |pad, cx| pad.open_settings(window, cx)))
                .unwrap();
            let page = cx.update(|cx| pad.read(cx).settings_page()).unwrap();
            cx.update_window(handle, |_, window, cx| {
                page.update(cx, |page, cx| page.open_feedback_with(sources, window, cx))
            })
            .unwrap();
            (handle, cx.update(|cx| page.read(cx).feedback().cloned()).unwrap())
        } else {
            // The screenshot is of the page's window, as it was when Send Feedback opened.
            cx.update_window(handle, |_, window, cx| window.render_frame(cx)).unwrap();
            let shot = cx.capture_screenshot(handle).unwrap();
            let mut png = Vec::new();
            shot.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
            let camera: pile::feedback::Camera = Box::new(move || Some(png.clone()));
            // As the app opens it, or `PILE_SNAPSHOT_HEIGHT` tall, to see all of it.
            let (window, view) = match tall {
                Some(height) => {
                    let pile = pile.clone();
                    let (window, view) = cx
                        .update(|cx| {
                            gpui_kit::open_window(options(560., height, "Send Feedback", cx), cx, |window, cx| {
                                cx.new(|cx| pile::feedback::Feedback::new(pile, sources, Some(camera), window, cx))
                            })
                        })
                        .unwrap();
                    (window, view)
                }
                None => {
                    cx.update(|cx| pile::feedback::open_with(sources, Some(camera), cx));
                    cx.update(|cx| pile::feedback::window(cx)).unwrap()
                }
            };
            tall_window = Some(window);
            (window, view)
        };
        if state != "1" {
            cx.update_window(window, |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.message().update(cx, |message, cx| message.set_value(FEEDBACK_MESSAGE, window, cx));
                    view.set_screenshot(true, cx);
                    view.set_diagnostics(matches!(state.as_str(), "diagnostics" | "names"), cx);
                    view.set_names(state == "names", cx);
                })
            })
            .unwrap();
        }
        // Reading the diagnostics and decoding the screenshot happen off the main thread.
        for _ in 0..300 {
            cx.run_until_parked();
            let read = cx.update(|cx| {
                let view = view.read(cx);
                !view.includes().diagnostics || view.diagnostics_shown().is_some()
            });
            if read {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    for _ in 0..12 {
        cx.advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    let handle = if let Some(window) = tall_window {
        window
    } else if settings.is_some() && !phone {
        cx.update(|cx| pile::settings_page::window(cx)).unwrap().0
    } else if shortcuts.is_some() {
        cx.update(|cx| pile::shortcuts::window(cx)).unwrap().0
    } else {
        handle
    };
    // The state asked for, on the page as it is now.
    let page = page.or_else(|| {
        cx.update(|cx| match phone {
            true => pad.read(cx).settings_page(),
            false => pile::settings_page::window(cx).map(|(_, page)| page),
        })
    });
    let mut waiting = None;
    if let (Some(state), Some(page)) = (settings.as_deref(), page) {
        cx.update_window(handle, |_, window, cx| {
            page.update(cx, |page, cx| match state {
                "join" => page.show_join(window, cx),
                "s3" => page.show_s3(window, cx),
                "agent-open" => page.change_agent(window, cx),
                "waiting" => page.sign_in(window, cx),
                "asks" => page.toggle_asks(cx),
                "kit" => page.open_kit(cx),
                "kit-check" => page.check_kit_words(window, cx),
                "recover" => page.show_recover(window, cx),
                "words" => {
                    page.ask_show_words(cx);
                    page.show_words(cx);
                }
                _ => {}
            })
        })
        .unwrap();
        if state == "waiting" {
            // The wait for the browser runs off the UI thread and blocks it until it ends:
            // drawn as it starts, then let go.
            waiting = Some(page.clone());
        } else {
            for _ in 0..4 {
                cx.advance_clock(std::time::Duration::from_millis(100));
                cx.run_until_parked();
            }
        }
        // The server's states go over the network (threads): stepped until they show.
        let until = |cx: &mut HeadlessAppContext, text: &str| {
            for _ in 0..1000 {
                cx.run_until_parked();
                if cx.update(|cx| page.read(cx).visible_text(cx)).contains(text) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("{state}: never showed {text:?}");
        };
        match state {
            "server" | "server-update" => until(&mut cx, "Laptop — added"),
            "server-add" | "server-compare" => {
                until(&mut cx, "Laptop — added");
                cx.update_window(handle, |_, window, cx| page.update(cx, |page, cx| page.server_add_named("iPhone", window, cx)))
                    .unwrap();
                until(&mut cx, "pile:j1.");
                if state == "server-compare" {
                    let text = cx.update(|cx| page.read(cx).visible_text(cx));
                    let code = text.lines().find(|l| l.starts_with("pile:j1.")).unwrap().to_owned();
                    std::thread::spawn(move || {
                        let invite = pile_protocol::invite::Invite::parse(&code).unwrap();
                        let key = pile_protocol::device::DeviceKey::generate().unwrap();
                        let _ = pile_sync::server::ServerStore::join(&invite, key, std::time::Duration::from_secs(60), |_| {});
                    });
                    until(&mut cx, "Does iPhone show");
                }
            }
            "server-join" => {
                let mac: pile_sync::connection::Connection = joining_mac.take().unwrap();
                let store = mac.server.as_ref().unwrap().store().unwrap();
                let invitation = store.invite(false, "iPhone", &mac.keys().unwrap()).unwrap();
                let code = invitation.code();
                cx.update_window(handle, |_, window, cx| page.update(cx, |page, cx| page.open_code(&code, window, cx))).unwrap();
                until(&mut cx, "shows ");
            }
            // Settings → Move to pile's server, with the native server over the bucket's
            // folder and its setup code: the steps as they went, then what finishing deletes.
            "moved" | "move-finish" => {
                until(&mut cx, "Move to pile's server");
                let running = pile_server_native::Running::folder(&bucket, pile_server_native::Options::default()).unwrap();
                let code = running.started.setup.clone().unwrap().code();
                // Kept up until the picture is taken.
                std::mem::forget(running);
                cx.update_window(handle, |_, window, cx| page.update(cx, |page, cx| page.move_with(&code, window, cx))).unwrap();
                until(&mut cx, "Moved: this device syncs through pile's server.");
                if state == "move-finish" {
                    cx.update_window(handle, |_, _, cx| page.update(cx, |page, cx| page.check_finish(cx))).unwrap();
                    until(&mut cx, "Delete these keys");
                }
            }
            _ => {}
        }
    }
    // PILE_SNAPSHOT_KIT_HTML=path, connected: the recovery kit's page for the scratch connection,
    // as Save Recovery Kit… writes it.
    if let Ok(path) = std::env::var("PILE_SNAPSHOT_KIT_HTML")
        && let Some(connection) = cx.update(|cx| pile::sync::connection(cx))
    {
        let words = connection.words().unwrap();
        let date = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
        let html = pile::recovery_kit::page(&connection, &words, "Sahil's MacBook Pro", &date);
        std::fs::write(&path, html).unwrap();
        println!("{path}: the recovery kit");
    }
    // The window reports the system appearance when it opens; override it afterwards.
    if std::env::var("PILE_APPEARANCE").as_deref() == Ok("dark") {
        cx.update(|cx| pile::style::set(pile::style::Appearance::Dark, cx));
        cx.update(|cx| cx.refresh_windows());
    }
    let state = cx.update(|cx| format!("{:?}", pad.read(cx).save_state()));
    println!("save state: {state}");
    if std::env::var_os("PILE_SNAPSHOT_BEHIND").is_some() {
        let (other, _) = cx
            .update(|cx| {
                let mut options = pile::window_options(true, cx);
                options.show = false;
                gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| gpui_kit::EmptyView))
            })
            .unwrap();
        cx.update_window(other, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
    }
    if std::env::var_os("PILE_SNAPSHOT_IDLE").is_some() {
        for _ in 0..3 {
            cx.advance_clock(std::time::Duration::from_millis(600));
            cx.run_until_parked();
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.run_until_parked();
        }
    }
    if let Some((x, y)) = std::env::var("PILE_SNAPSHOT_POINTER").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
    }) {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let moved = gpui_kit::MouseMoveEvent {
                position: gpui_kit::point(px(x), px(y)),
                ..Default::default()
            };
            window.dispatch_event(moved.to_platform_input(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let ms = std::env::var("PILE_SNAPSHOT_POINTER_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
            .unwrap_or(400);
        cx.advance_clock(std::time::Duration::from_millis(ms));
        cx.run_until_parked();
    }
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let top = cx.update(|cx| pad.read(cx).scroll_top(cx));
    println!("scroll top: {top:?}");
    let image = cx.capture_screenshot(handle).unwrap();
    image.save(&out).unwrap();
    println!("{out}: {}x{}", image.width(), image.height());
    if let Some(page) = waiting {
        cx.update(|cx| page.update(cx, |page, cx| page.cancel_sign_in(cx)));
    }
}

/// pile's own server, natively over `dir`, with this Mac as its first device, a laptop added
/// by it and an old phone added and then removed: the server, this Mac's connection, and the
/// bundle Settings would put up (the one the server runs, or with `newer` another).
fn server_pile(
    dir: &std::path::Path,
    newer: bool,
) -> (pile_server_native::Running, pile_sync::connection::Connection, Arc<pile_sync::server_bundle::ServerBundle>) {
    use pile_sync::server::ServerStore;
    let made = |n: u8| {
        let js = format!("export default {{}} // {n}\n");
        let file = format!("shim.js\tapplication/javascript+module\t{}\n{js}", js.len());
        Arc::new(pile_sync::server_bundle::ServerBundle::parse(file.as_bytes()).unwrap())
    };
    let running_bundle = made(1);
    let options = pile_server_native::Options { bundle: Some(running_bundle.sha256.clone()), ..Default::default() };
    let running = pile_server_native::Running::folder(dir, options).unwrap();
    let setup = running.started.setup.clone().unwrap();
    let key = pile_protocol::device::DeviceKey::generate().unwrap();
    let store = ServerStore::setup(&setup, key.clone()).unwrap();
    let master = pile_sync::Keys::generate().unwrap();
    let keys = pile_sync::Keys::new(&master);
    for (name, removed) in [("Laptop", false), ("Old iPhone", true)] {
        let invitation = store.invite(false, name, &keys).unwrap();
        let invite = invitation.invite.clone();
        let joining = std::thread::spawn(move || {
            let key = pile_protocol::device::DeviceKey::generate().unwrap();
            ServerStore::join(&invite, key, std::time::Duration::from_secs(30), |_| {}).unwrap().0.device()
        });
        store.confirm(&invitation, Some(&master), std::time::Duration::from_secs(30), |_| true).unwrap();
        let device = joining.join().unwrap();
        if removed {
            store.remove(device).unwrap();
        }
    }
    let mac = pile_sync::connection::Connection::on_server(store.server(), &key, &master);
    (running, mac, if newer { made(2) } else { running_bundle })
}

const FEEDBACK_MESSAGE: &str = "The sidebar didn't show today's page after I renamed it. It came back \
     when I restarted pile.";

/// Where `PILE_SNAPSHOT_FEEDBACK`'s diagnostics come from: a log, a parser fault and a crash
/// report made up in `home`'s `Library/Logs` and the scratch `pile`, which gets a note to be
/// named in them.
fn feedback_sources(home: &std::path::Path, pile: &PileDir) -> pile::feedback::Sources {
    let note = pile.root().join("Garden plans.md");
    std::fs::write(&note, "- [ ] tomatoes by the fence\n").unwrap();
    let faults = pile.private().join("faults");
    std::fs::create_dir_all(&faults).unwrap();
    std::fs::write(
        faults.join("01J9ZK3Q6V8M2T4N7R1B5C0D9E-20261031T091512.204Z-0.md"),
        format!(
            "# Parser fault\n\nPage: {}\n\nparser panicked\n\n````text\n- [ ] tomatoes by the fence\n````\n",
            note.display()
        ),
    )
    .unwrap();
    let crashes = home.join("Library/Logs/DiagnosticReports");
    std::fs::create_dir_all(&crashes).unwrap();
    std::fs::write(
        crashes.join("pile-2026-10-30-181204.ips"),
        concat!(
            r#"{"app_name":"pile","timestamp":"2026-10-30 18:12:04.00 +0530","app_version":"0.0.1","build_version":"3d7287e"}"#,
            "\n",
            r#"{"exception":{"type":"EXC_CRASH","signal":"SIGABRT"},"termination":{"indicator":"Abort trap: 6"},"faultingThread":0,"#,
            r#""threads":[{"frames":[{"imageIndex":1,"imageOffset":38500,"symbol":"__pthread_kill","symbolLocation":8},"#,
            r#"{"imageIndex":0,"imageOffset":4096,"symbol":"pile::sidebar::Sidebar::render","symbolLocation":212}]}],"#,
            r#""usedImages":[{"name":"pile","uuid":"5E3C8765-1E40-3749-B57E-F0582CA8A70B","base":4294967296},{"name":"libsystem_kernel.dylib"}]}"#,
        ),
    )
    .unwrap();
    let log = home.join("Library/Logs/pile/pile.log");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(
        &log,
        format!(
            "--- pile 0.0.1 started 2026-10-31T09:12:04Z ---\n\
             pile sync: couldn't reach the bucket: operation timed out\n\
             pile: couldn't save {}: No space left on device\n\
             --- pile 0.0.1 started 2026-10-31T11:40:19Z ---\n\
             thread 'main' panicked at crates/pile/src/sidebar.rs:412:31:\n\
             byte index 7 is not a char boundary; it is inside 'é' (bytes 6..8) of `Café list`\n",
            note.display()
        ),
    )
    .unwrap();
    pile::feedback::Sources {
        system: pile::feedback::System {
            version: "0.0.1".into(),
            commit: Some("fac957b".into()),
            os: "macOS Version 27.0.1 (Build 26A434)".into(),
            device: "Mac16,12".into(),
        },
        log: Some(log),
        crash_reports: Some(crashes),
        home: Some(home.to_path_buf()),
    }
}
