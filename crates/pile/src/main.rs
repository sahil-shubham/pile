use std::time::SystemTime;

use futures::StreamExt;
use pile::{routes, windows};
use pile_core::PileDir;
use pile_core::perf::mark;

fn main() {
    let main_at = SystemTime::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("history") => std::process::exit(pile::history::run(&args[1..])),
        Some("check") => std::process::exit(pile::check::run(&args[1..])),
        Some("sync") => std::process::exit(pile::sync::cli(&args[1..])),
        Some("import") => std::process::exit(pile::import_flow::cli(&args[1..])),
        Some("manual") => std::process::exit(pile::manual::cli(&args[1..])),
        Some(command @ ("snapshots" | "backup" | "restore")) => {
            std::process::exit(pile::snapshots_cli::run(command, &args[1..]))
        }
        Some("perf") => {
            let code = match PileDir::from_env() {
                Ok(dir) => pile::perf::report(&dir.private()),
                Err(error) => {
                    eprintln!("pile: {error}");
                    1
                }
            };
            std::process::exit(code);
        }
        _ => {}
    }
    // `pile path[:line]`, or a bare `pile` from the installed app's link: hand it to the running
    // pile (or start it) and exit.
    let request = args
        .first()
        .filter(|a| !a.starts_with('-'))
        .map(|arg| routes::parse_arg(arg, &std::env::current_dir().unwrap_or_default()));
    if (request.is_some() || routes::from_terminal())
        && !pile::perf::bench_mode()
        && routes::hand_off(request.as_ref())
    {
        return;
    }

    if pile::perf::bench_mode() && std::env::var_os("PILE_DIR").is_none() {
        eprintln!("pile: PILE_BENCH types into today's page; point PILE_DIR at a scratch folder");
        std::process::exit(2);
    }

    // What pile writes to stderr, kept for Help → Send Feedback… when no terminal shows it (a
    // measured launch keeps its stderr).
    if !pile::perf::bench_mode() {
        pile::feedback::keep_log();
    }

    if pile::perf::bench_mode() {
        // A measured launch must end: if the window never becomes key (screen locked, another
        // app holding focus), report it and exit instead of hanging the benchmark.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(30));
            println!(
                r#"{{"k":"timeout","reason":"no typeable frame within 30 s (screen locked or unfocused?)"}}"#
            );
            std::process::exit(3);
        });
    }

    let pile_dir = match PileDir::from_env().and_then(|dir| dir.ensure().map(|()| dir)) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("pile: can't use the pile folder: {error}");
            std::process::exit(1);
        }
    };

    mark("main");
    let app = gpui_kit::application();
    mark("platform");
    // Finder, the Dock and `pile path` deliver files as URLs, possibly before the app has finished
    // launching; they wait in this channel.
    let (urls, mut incoming) = futures::channel::mpsc::unbounded::<Vec<String>>();
    app.on_open_urls(move |list| {
        let _ = urls.unbounded_send(list);
    });
    app.on_reopen(|cx| {
        if windows::pads(cx).is_empty() {
            windows::show_today(cx);
        }
    });
    app.run(move |cx| {
        mark("launched");
        pile::init(cx);
        mark("init");
        // Ask to come forward now, so becoming key overlaps building the window.
        cx.activate(true);
        // Measured launches (PILE_BENCH) behave exactly like real ones: focused, in front.
        let private = pile_dir.private();
        let root = pile_dir.root().to_path_buf();
        windows::init(pile_dir, cx);
        pile::backup::start(cx);
        #[cfg(target_os = "macos")]
        pile::update::start(cx);
        pile::sync::start(None, cx);
        // The writer's own Vim config: the Insert-mode escapes their Vim keys follow (`jk`).
        if let Some(places) = pile_vim::config::Places::from_env(Some(root)) {
            pile::vim_config::start(places, cx);
        }
        // Started to open something (`pile .`, Finder, the Dock): open just that. Otherwise, or if
        // it opened nothing, today's page.
        let mut requests: Vec<routes::Request> = request.into_iter().collect();
        while let Ok(list) = incoming.try_recv() {
            requests.extend(list.iter().filter_map(|url| routes::parse_url(url)));
        }
        for request in &requests {
            windows::open(&request.path, request.line, cx);
        }
        let first = windows::pads(cx)
            .into_iter()
            .next()
            .unwrap_or_else(|| windows::open_main(cx));
        mark("first_draw");
        let pad = first.pad.clone();
        first.update(cx, |_, window, _| {
            pile::perf::start(&private, main_at, window, pad);
            // Nothing needs the menu bar before the page is on screen.
            window.on_next_frame(|_, cx| pile::set_menus(cx));
        });
        cx.spawn(async move |cx| {
            while let Some(list) = incoming.next().await {
                cx.update(|cx| {
                    for request in list.iter().filter_map(|url| routes::parse_url(url)) {
                        windows::open(&request.path, request.line, cx);
                    }
                });
            }
        })
        .detach();
    });
}
