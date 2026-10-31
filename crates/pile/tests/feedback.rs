//! Send Feedback, through a real (headless) window: nothing is attached until it's ticked; what
//! would go is what the window shows, byte for byte, in the email's files and in the folder Save
//! to Downloads makes; and a pile's text never goes, nor the names of its notes unless they're
//! ticked. The diagnostics are read from a log, a parser fault and a crash report made up in a
//! scratch folder, each carrying a page's words the way a real one could.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use pile::feedback::{Bundle, Feedback, Sources, System};
use pile_core::PileDir;

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";

/// Written in a page, and in each place a page's words can reach: never sent.
const SECRET: &str = "the heron keeps the blue key";
/// The note's name: sent only when names are ticked.
const NOTE: &str = "Heron plans.md";

fn screenshot() -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/images/screenshot-144.png"))
        .unwrap()
}

/// A pile with `NOTE` in it, and diagnostics that carry its name and its words: a fault keeping
/// the text it couldn't parse, a log line saving it and a panic quoting it, a crash report whose
/// note quotes it.
fn seeded(dir: &Path) -> (PileDir, Sources) {
    let pile = PileDir::new(dir.join("Pile"), MAC);
    pile.ensure().unwrap();
    let note = pile.root().join(NOTE);
    fs::write(&note, format!("# Plans\n\n- {SECRET}\n")).unwrap();
    let faults = pile.private().join("faults");
    fs::create_dir_all(&faults).unwrap();
    fs::write(
        faults.join(format!("{MAC}-20261031T091512.204Z-0.md")),
        format!(
            "# Parser fault\n\nPage: {}\n\nbyte index 4 is not a char boundary of `{SECRET}`\n\n````text\n- {SECRET}\n````\n",
            note.display()
        ),
    )
    .unwrap();
    let crashes = dir.join("DiagnosticReports");
    fs::create_dir_all(&crashes).unwrap();
    fs::write(
        crashes.join("pile-2026-10-30-181204.ips"),
        format!(
            "{}\n{}",
            r#"{"app_name":"pile","timestamp":"2026-10-30 18:12:04.00 +0530","app_version":"0.0.1","build_version":"fac957b"}"#,
            serde_json::json!({
                "exception": {"type": "EXC_CRASH", "signal": "SIGABRT"},
                "asi": {"pile": [format!("slicing \"{SECRET}\"")]},
                "faultingThread": 0,
                "threads": [{"frames": [{"imageIndex": 0, "imageOffset": 4096, "symbol": "pile::pad::Pad::render", "symbolLocation": 12}]}],
                "usedImages": [{"name": "pile", "uuid": "ABC", "base": 4294967296u64}],
            })
        ),
    )
    .unwrap();
    // Someone else's crash, which isn't pile's to send.
    fs::write(crashes.join("Mail-2026-10-30-181204.ips"), "{}\n{}").unwrap();
    let log = dir.join("Logs/pile.log");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(
        &log,
        format!(
            "--- pile 0.0.1 started 2026-10-31T09:12:04Z ---\n\
             pile: couldn't save {}: disk full\n\
             thread 'main' panicked at crates/pile/src/pad.rs:9:5:\n\
             byte index 4 is not a char boundary; it is inside 'é' (bytes 3..5) of `{SECRET}`\n",
            note.display()
        ),
    )
    .unwrap();
    let sources = Sources {
        system: System {
            version: "0.0.1".into(),
            commit: Some("fac957b".into()),
            os: "macOS Version 27.0.1 (Build 26A434)".into(),
            device: "Mac16,12".into(),
        },
        log: Some(log),
        crash_reports: Some(crashes),
        home: None,
    };
    (pile, sources)
}

fn open(cx: &mut TestAppContext, pile: &PileDir, sources: Sources) -> (AnyWindowHandle, Entity<Feedback>) {
    let pile = pile.clone();
    cx.update(|cx| {
        pile::init(cx);
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx);
    });
    cx.run_until_parked();
    let shot = screenshot();
    cx.update(|cx| pile::feedback::open_with(sources, Some(Box::new(move || Some(shot.clone()))), cx));
    cx.run_until_parked();
    cx.update(|cx| pile::feedback::window(cx)).expect("Send Feedback is open")
}

/// Every file in `dir`, by name.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (e.file_name().to_string_lossy().into_owned(), fs::read(e.path()).unwrap())
        })
        .collect()
}

fn holds(bytes: &[u8], text: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(text)
}

#[gpui_kit::test]
fn nothing_is_attached_until_ticked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (pile, sources) = seeded(&dir.path().canonicalize().unwrap());
    let (window, view) = open(cx, &pile, sources);
    // Return in the box starts a new line (pile's own fields take it as submit).
    cx.simulate_input(window, "It froze");
    cx.simulate_keystrokes(window, "enter");
    cx.simulate_input(window, "when I pasted a photo.");
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        let includes = view.includes();
        assert!(!includes.screenshot && !includes.diagnostics && !includes.names, "{includes:?}");
        assert_eq!(view.diagnostics_shown(), None);
        assert_eq!(view.screenshot_shown(), None);
        assert_eq!(
            view.bundle(cx),
            Some(Bundle { message: "It froze\nwhen I pasted a photo.".into(), attachments: vec![] })
        );
    });
    // Saved, it's the message alone.
    let downloads = tempfile::tempdir().unwrap();
    let saved = cx.update(|cx| view.read(cx).save_to(downloads.path(), cx)).unwrap();
    assert_eq!(
        files(&saved).into_keys().collect::<Vec<_>>(),
        ["message.txt"],
        "{}",
        saved.display()
    );
}

#[gpui_kit::test]
fn what_goes_is_what_the_window_shows_and_never_a_pages_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (pile, sources) = seeded(&dir.path().canonicalize().unwrap());
    let (window, view) = open(cx, &pile, sources);
    cx.simulate_input(window, "It froze when I pasted a photo.");
    view.update(cx, |view, cx| {
        view.set_diagnostics(true, cx);
        view.set_screenshot(true, cx);
    });
    cx.run_until_parked();

    let (shown, bundle) = cx.update(|cx| {
        let view = view.read(cx);
        let shown = view.diagnostics_shown().expect("the diagnostics are read").to_owned();
        assert_eq!(view.screenshot_shown(), Some(screenshot().as_slice()));
        (shown, view.bundle(cx).unwrap())
    });
    // What it says: the build, the system, the fault, pile's crash and the log, names hidden.
    for said in [
        "pile 0.0.1 (fac957b)",
        "macOS Version 27.0.1 (Build 26A434), Mac16,12",
        "Page: ‹a note›",
        "The page's text it kept (",
        "pile-2026-10-30-181204.ips",
        "Exception: EXC_CRASH SIGABRT",
        " 0 pile pile::pad::Pad::render + 12",
        "/Pile/‹a note›: disk full",
        "of `…`",
    ] {
        assert!(shown.contains(said), "{said:?} isn't in:\n{shown}");
    }
    assert!(!shown.contains("Mail-"), "another app's crash:\n{shown}");
    for kept_out in [SECRET, "heron", "Heron"] {
        assert!(!shown.contains(kept_out), "{kept_out:?} is in:\n{shown}");
    }

    // The email's files are the diagnostics shown and the screenshot shown, nothing else.
    assert_eq!(bundle.message, "It froze when I pasted a photo.");
    assert_eq!(
        bundle.attachments,
        vec![("diagnostics.txt", shown.clone().into_bytes()), ("screenshot.png", screenshot())]
    );
    let downloads = tempfile::tempdir().unwrap();
    let saved = cx.update(|cx| view.read(cx).save_to(downloads.path(), cx)).unwrap();
    let saved_files = files(&saved);
    assert_eq!(
        saved_files,
        BTreeMap::from([
            ("message.txt".to_owned(), b"It froze when I pasted a photo.".to_vec()),
            ("diagnostics.txt".to_owned(), shown.clone().into_bytes()),
            ("screenshot.png".to_owned(), screenshot()),
        ])
    );
    for (name, bytes) in &saved_files {
        assert!(!holds(bytes, SECRET), "{name} holds the page's words");
    }

    // Names, once ticked: the note's name goes, its words still don't.
    view.update(cx, |view, cx| view.set_names(true, cx));
    let named = cx.update(|cx| view.read(cx).diagnostics_shown().unwrap().to_owned());
    assert!(named.contains(&format!("Page: {NOTE}")), "{named}");
    assert!(!named.contains(SECRET), "{named}");
    let bundle = cx.update(|cx| view.read(cx).bundle(cx).unwrap());
    assert_eq!(bundle.attachments[0], ("diagnostics.txt", named.into_bytes()));
}

/// A second save the same minute gets a folder of its own.
#[gpui_kit::test]
fn saving_twice_keeps_both(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (pile, sources) = seeded(&dir.path().canonicalize().unwrap());
    let (window, view) = open(cx, &pile, sources);
    cx.simulate_input(window, "Two.");
    let downloads = tempfile::tempdir().unwrap();
    let save = |cx: &mut TestAppContext| -> PathBuf {
        cx.update(|cx| view.read(cx).save_to(downloads.path(), cx)).unwrap()
    };
    let (first, second) = (save(cx), save(cx));
    assert_ne!(first, second);
    assert!(first.exists() && second.exists());
}
