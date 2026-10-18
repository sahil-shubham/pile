//! Text arriving from elsewhere (an agent's answer streaming into a note) while you write: your
//! caret, selection and input-method composition stay where they are, ⌘Z and Vim's `u` take back
//! only what you did, and the log says who wrote what (`PLAN-threads.md` T-I3, T1). Through a
//! real (headless) window and the real key bindings, on a pile in a temporary folder.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, EntityInputHandler, TestAppContext};
use pile::pad::Pad;
use pile::vim::Mode;
use pile_core::log::{Record, history};
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{Page, PileDir, Src};

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let pile = cx.update(|cx| pile::windows::pile(cx));
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
    }

    /// The agent's text, at byte `at` of the page.
    fn agent(&mut self, at: usize, text: &str) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| {
                    pad.insert_elsewhere(at, text, Src::Agent, window, cx);
                })
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn selection(&mut self) -> std::ops::Range<usize> {
        self.cx
            .update(|cx| self.pad.read(cx).editor().read(cx).selected_range())
    }

    fn mode(&mut self) -> Option<Mode> {
        self.cx.update(|cx| self.pad.read(cx).vim_mode())
    }

    /// Today's page's edits as logged: (source, inserted text).
    fn logged(&mut self) -> Vec<(Src, String)> {
        self.settle();
        let path = self.pile.root().join(format!("days/{}.md", day_of(&now())));
        let text = std::fs::read_to_string(&path).unwrap();
        let id = pile_core::doc::doc_id(&Page::parse(&text), &path, &self.pile.private());
        history(&self.pile.private(), self.pile.writer(), &id)
            .unwrap()
            .into_iter()
            .filter_map(|record| match record {
                Record::Edit { src, ops, .. } => {
                    Some((src, ops.into_iter().map(|op| op.text).collect()))
                }
                _ => None,
            })
            .collect()
    }
}

/// A small deterministic generator, so a failure replays.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// What the page should hold: every character ever written, in order, with who wrote it and
/// whether it's been deleted (deleted text comes back on undo, where it was).
#[derive(Default)]
struct Model {
    chars: Vec<(char, bool, bool)>,
    caret: usize,
}

impl Model {
    fn text(&self) -> String {
        self.chars.iter().filter(|c| !c.2).map(|c| c.0).collect()
    }

    /// Everything the agent wrote, as it reads once all your edits are undone.
    fn agent_only(&self) -> String {
        self.chars.iter().filter(|c| c.1).map(|c| c.0).collect()
    }

    /// Where text written at live offset `at` goes: after the `at`-th character still there,
    /// before any deleted text at that spot.
    fn index(&self, at: usize) -> usize {
        if at == 0 {
            return 0;
        }
        let mut live = 0;
        for (i, c) in self.chars.iter().enumerate() {
            if !c.2 {
                live += 1;
                if live == at {
                    return i + 1;
                }
            }
        }
        unreachable!()
    }

    fn live_index(&self, at: usize) -> usize {
        self.chars
            .iter()
            .enumerate()
            .filter(|c| !c.1.2)
            .nth(at)
            .unwrap()
            .0
    }

    fn insert(&mut self, at: usize, text: &str, agent: bool) {
        let i = self.index(at);
        self.chars
            .splice(i..i, text.chars().map(|c| (c, agent, false)));
        if agent {
            if self.caret > at {
                self.caret += text.len();
            }
        } else {
            self.caret += text.len();
        }
    }
}

#[gpui_kit::test]
fn the_agent_writing_never_moves_your_caret_or_your_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut model = Model::default();

    for step in 0..600 {
        let len = model.text().len();
        match rng.below(10) {
            // Typing, the most common thing.
            0..=3 => {
                let c = (b'a' + rng.below(26) as u8) as char;
                app.input(&c.to_string());
                model.insert(model.caret, &c.to_string(), false);
            }
            4 if model.caret > 0 => {
                app.keys("backspace");
                let i = model.live_index(model.caret - 1);
                model.chars[i].2 = true;
                model.caret -= 1;
            }
            5 if model.caret > 0 => {
                app.keys("left");
                model.caret -= 1;
            }
            6 if model.caret < len => {
                app.keys("right");
                model.caret += 1;
            }
            // The agent: anywhere, often right at the caret.
            _ => {
                let at = if rng.below(3) == 0 {
                    model.caret
                } else {
                    rng.below(len + 1)
                };
                let text: String = (0..1 + rng.below(4))
                    .map(|_| (b'A' + rng.below(26) as u8) as char)
                    .collect();
                app.agent(at, &text);
                model.insert(at, &text, true);
            }
        }
        assert_eq!(app.body(), model.text(), "step {step}");
        assert_eq!(app.selection(), model.caret..model.caret, "step {step}");
    }

    // Undo takes back every edit of yours, and only yours.
    let written = model.text();
    for _ in 0..600 {
        app.keys("cmd-z");
    }
    assert_eq!(app.body(), model.agent_only());
    for _ in 0..600 {
        app.keys("cmd-shift-z");
    }
    assert_eq!(app.body(), written, "redo brings it all back");
}

#[gpui_kit::test]
fn a_selection_stays_on_its_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("one two three");
    app.keys("alt-left shift-alt-left");
    assert_eq!(
        app.selection(),
        4..8,
        "two and the space after it, selected"
    );
    app.agent(0, "> ");
    app.agent(6, "and ");
    let end = app.body().len();
    app.agent(end, " four");
    assert_eq!(app.body(), "> one and two three four");
    assert_eq!(app.selection(), 10..14);
    app.keys("backspace");
    assert_eq!(
        app.body(),
        "> one and three four",
        "the selection still selects \"two \""
    );
}

#[gpui_kit::test]
fn the_log_says_who_wrote_what(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // Typing on both sides of the agent's text, with no pause for a batch to end.
    app.input("ab");
    app.agent(1, "XY");
    app.input("c");
    app.agent(0, "Z");
    app.input("d");
    assert_eq!(app.body(), "ZaXYbcd");
    let edits: Vec<_> = app
        .logged()
        .into_iter()
        .filter(|(src, _)| *src != Src::Meta)
        .collect();
    let agent: Vec<&str> = edits
        .iter()
        .filter(|(src, _)| *src == Src::Agent)
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(agent, ["XY", "Z"]);
    for (src, text) in &edits {
        if *src != Src::Agent {
            assert!(
                !text.chars().any(|c| c.is_ascii_uppercase()),
                "{src:?} logged the agent's text: {text:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn vim_u_takes_back_the_insert_session_and_leaves_the_agents_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.cx.run_until_parked();
    app.keys("i");
    app.input("first");
    app.keys("escape");
    app.keys("A");
    app.input(" second");
    app.agent(0, "AGENT ");
    app.input(" more");
    let end = app.body().len();
    app.agent(end, " END");
    app.keys("escape");
    assert_eq!(app.mode(), Some(Mode::Normal));
    assert_eq!(app.body(), "AGENT first second more END");

    app.keys("u");
    assert_eq!(
        app.body(),
        "AGENT first END",
        "the whole second Insert session"
    );
    app.keys("u");
    assert_eq!(app.body(), "AGENT  END");
    app.keys("ctrl-r ctrl-r");
    assert_eq!(app.body(), "AGENT first second more END");
}

#[gpui_kit::test]
fn a_composition_survives_the_agents_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("ab");
    let editor = app.cx.update(|cx| app.pad.read(cx).editor().clone());
    let compose = |app: &mut App, text: &str, commit: bool| {
        let editor = editor.clone();
        app.cx
            .update_window(app.window, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    if commit {
                        editor.replace_text_in_range(None, text, window, cx);
                    } else {
                        editor.replace_and_mark_text_in_range(None, text, None, window, cx);
                    }
                })
            })
            .unwrap();
        app.cx.run_until_parked();
    };
    // An input method composing at the caret, after "ab".
    compose(&mut app, "か", false);
    app.agent(0, "Z");
    compose(&mut app, "かん", false);
    app.agent(1, "Y");
    compose(&mut app, "漢", true);
    assert_eq!(app.body(), "ZYab漢");
    app.input("!");
    assert_eq!(app.body(), "ZYab漢!");
    app.keys("cmd-z");
    assert_eq!(app.body(), "ZYab漢", "your last edit");
    app.keys("cmd-z");
    assert_eq!(app.body(), "ZYab", "the composed word");
}
