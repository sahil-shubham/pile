//! File → Import from Obsidian…, drawn by the real window with Metal, off screen, in light and
//! dark: the vaults to choose from, what importing one would do, and what it did; and the import
//! itself, into this pile, leaving the vault as it was.
//!
//! `FEEDBACK_RENDERS=1` also writes what was drawn to `target/feedback-renders/import/`.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Result,
    SharedString, WindowBounds, px, size,
};
use pile::import_flow::{ImportView, Stage};
use pile::style::Appearance;
use pile_core::PileDir;
use pile_core::time::set_now;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

struct Win {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    view: Entity<ImportView>,
    pile: PileDir,
    vault: PathBuf,
    tag: &'static str,
    _dir: tempfile::TempDir,
}

/// A small vault like Sahil's: days named `MMM DD, YYYY` in "Daily Notes" with the template
/// beside them, one written `MMM D, YYYY`, pictures in "Assets", a few folders.
fn vault(root: &Path) -> PathBuf {
    let vault = root.join("Second Brain");
    let files: &[(&str, &str)] = &[
        (".obsidian/daily-notes.json", r#"{"format": "MMM DD, YYYY", "folder": "Daily Notes", "template": "Daily Notes/Template"}"#),
        (".obsidian/app.json", r#"{"attachmentFolderPath": "Assets"}"#),
        (".trash/Old.md", "gone\n"),
        ("Daily Notes/Oct 01, 2024.md", "Planned the week. [[Work/Plan]]\n"),
        ("Daily Notes/Oct 02, 2024.md", "Rain.\n"),
        ("Daily Notes/Nov 6, 2023.md", "The other way.\n"),
        ("Daily Notes/Template.md", "# {{date}}\n"),
        ("Work/Plan.md", "Started [[Oct 01, 2024]]. %% later %%\n"),
        ("Work/Notes.md", "See [[Oct 02, 2024|Wednesday]].\n"),
        ("Literature/Book.md", "Quotes.\n"),
        ("Assets/Pasted image.png", "png"),
        ("Board.canvas", "{}"),
    ];
    for (rel, text) in files {
        let path = vault.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    vault
}

impl Win {
    fn open(appearance: Appearance, tag: &'static str) -> Win {
        set_now(Some("2026-10-31T10:00:00[Europe/Berlin]".parse().unwrap()));
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let pile = PileDir::new(root.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let vault = vault(&root);
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(pile::init);
        cx.update(|cx| pile::windows::init(pile.clone(), cx));
        let vaults = vec![vault.clone(), root.join("Work vault")];
        std::fs::create_dir_all(root.join("Work vault/.obsidian")).unwrap();
        let (window, view) = cx
            .update(|cx| {
                let mut options = pile::windows::window_options("Import from Obsidian", 600., 720., cx);
                options.window_bounds = Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(600.), px(720.)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| ImportView::new(pile.clone(), vaults, window, cx))
                })
            })
            .unwrap();
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        let mut win = Win {
            cx,
            window,
            view,
            pile,
            vault,
            tag,
            _dir: dir,
        };
        win.draw();
        win
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.cx.advance_clock(Duration::from_millis(60));
            self.cx.run_until_parked();
        }
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Draws until the stage is what `wanted` says, the import's work running on its own threads.
    fn until(&mut self, wanted: impl Fn(&Stage) -> bool) {
        let started = Instant::now();
        loop {
            self.draw();
            if self.cx.update(|cx| wanted(self.view.read(cx).stage())) {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "never got there");
            std::thread::sleep(Duration::from_millis(20));
        }
        self.draw();
    }

    fn render(&mut self, name: &str) {
        if std::env::var_os("FEEDBACK_RENDERS").is_none() {
            return;
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/feedback-renders/import");
        std::fs::create_dir_all(&out).unwrap();
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        shot.save(out.join(format!("{}-{name}.png", self.tag))).unwrap();
    }
}

fn files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push((path.clone(), std::fs::read(path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn choosing_a_vault_shows_the_plan_and_importing_brings_it_into_this_pile() {
    for (appearance, tag) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut win = Win::open(appearance, tag);
        win.render("1-choose");
        let before = files(&win.vault);

        let vault = win.vault.clone();
        win.cx.update(|cx| win.view.update(cx, |view, cx| view.choose_vault(vault, cx)));
        win.until(|stage| matches!(stage, Stage::Ready(_)));
        win.render("2-plan");
        let plan = win.cx.update(|cx| match win.view.read(cx).stage() {
            Stage::Ready(plan) => plan.clone(),
            _ => unreachable!(),
        });
        assert_eq!(plan.day_items(), 3);
        assert_eq!(plan.links, 2);

        // Leaving a folder out reads the vault again, without it.
        win.cx.update(|cx| win.view.update(cx, |view, cx| view.set_folder("Literature", false, cx)));
        win.until(|stage| matches!(stage, Stage::Ready(plan) if plan.left_files(&pile_import::Why::LeftOut) == 1));
        win.render("3-plan-without-literature");

        win.cx.update(|cx| win.view.update(cx, |view, cx| view.import(cx)));
        win.until(|stage| matches!(stage, Stage::Finished { .. }));
        win.render("4-done");

        let root = win.pile.root().to_path_buf();
        assert_eq!(std::fs::read_to_string(root.join("days/2024-10-02.md")).unwrap(), "Rain.\n");
        assert_eq!(
            std::fs::read_to_string(root.join("Work/Notes.md")).unwrap(),
            "See [[2024-10-02|Wednesday]].\n"
        );
        assert!(root.join("days/2023-11-06.md").exists());
        assert!(!root.join("Literature").exists(), "left out");
        assert!(root.join("notes/Imported from Obsidian 2026-10-31.md").exists());
        assert_eq!(files(&win.vault), before, "the vault isn't written");
    }
    set_now(None);
}
