use gpui_kit::{AppContext as _, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use pile::pad::Pad;
use pile_core::PileDir;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("history") {
        std::process::exit(pile::history::run(&args[1..]));
    }

    let pile_dir = match PileDir::from_env().and_then(|dir| dir.ensure().map(|()| dir)) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("pile: can't use the pile folder: {error}");
            std::process::exit(1);
        }
    };

    gpui_kit::application().run(move |cx| {
        pile::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(900.), px(820.)), cx)),
            titlebar: Some(TitlebarOptions {
                title: Some("pile".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Pad::new(pile_dir, window, cx))
        })
        .expect("failed to open the pile window");
        cx.activate(true);
    });
}
