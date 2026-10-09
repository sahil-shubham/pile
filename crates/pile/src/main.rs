use std::time::SystemTime;

use gpui_kit::AppContext as _;
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::perf::mark;

fn main() {
    let main_at = SystemTime::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("history") => std::process::exit(pile::history::run(&args[1..])),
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

    if pile::perf::bench_mode() && std::env::var_os("PILE_DIR").is_none() {
        eprintln!("pile: PILE_BENCH types into today's page; point PILE_DIR at a scratch folder");
        std::process::exit(2);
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
    app.run(move |cx| {
        mark("launched");
        pile::init(cx);
        mark("init");
        let bench = pile::perf::bench_mode();
        // A measured launch must not take focus from whatever the user is doing.
        let options = pile::window_options(!bench, cx);
        let private = pile_dir.private();
        let (window, pad) = gpui_kit::open_window(options, cx, |window, cx| {
            mark("window");
            cx.new(|cx| Pad::new(pile_dir, window, cx))
        })
        .expect("failed to open the pile window");
        mark("first_draw");
        window
            .update(cx, |_, window, _| {
                pile::perf::start(&private, main_at, window, pad)
            })
            .expect("window is open");
        if !bench {
            cx.activate(true);
        }
    });
}
