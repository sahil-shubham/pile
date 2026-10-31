//! Code highlighting with a fake highlighter (D17, `e6/code-images.md` §5 step 2): what the highlighter is given,
//! results mapped back to the block, classes carried through edits, and, through the element, classes reaching the
//! runs off the UI thread, a result reshaping only its block, and the language label.

use std::sync::{Arc, Mutex};

use pile_markdown::syntax::Syntax;
use pile_markdown::{ChangeSet, Edit, Text};

use super::*;

/// Classes by spelling: digit runs are numbers, `fn` and `let` keywords, `"…"` strings. Records every call.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(Option<String>, String, std::thread::ThreadId)>>,
}

impl Fake {
    fn classes(text: &str) -> Vec<(Range<usize>, CodeClass)> {
        let mut out = Vec::new();
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let start = i;
            if b[i] == b'"' {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
                out.push((start..i, CodeClass::String));
            } else if b[i].is_ascii_alphanumeric() {
                while i < b.len() && b[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let word = &text[start..i];
                if word.bytes().all(|c| c.is_ascii_digit()) {
                    out.push((start..i, CodeClass::Number));
                } else if word == "fn" || word == "let" {
                    out.push((start..i, CodeClass::Keyword));
                }
            } else {
                i += 1;
            }
        }
        out
    }
}

impl Highlighter for Fake {
    fn highlight(&self, lang: Option<&str>, text: &str) -> Vec<(Range<usize>, CodeClass)> {
        self.calls.lock().unwrap().push((lang.map(str::to_string), text.to_string(), std::thread::current().id()));
        Fake::classes(text)
    }
}

fn texts(doc: &str) -> Vec<CodeText> {
    let doc = Text::from(doc);
    let syntax = Syntax::parse(&doc);
    syntax.blocks().flat_map(|(start, block)| code_texts(&doc, start, block)).collect()
}

/// The document text each of `spans` (block-relative, in the block starting at `start`) covers, with its class.
fn shown(doc: &str, start: usize, spans: &[(Range<usize>, CodeClass)]) -> Vec<(String, CodeClass)> {
    spans.iter().map(|(r, c)| (doc[start + r.start..start + r.end].to_string(), *c)).collect()
}

fn s(text: &str, class: CodeClass) -> (String, CodeClass) {
    (text.to_string(), class)
}

#[test]
fn the_highlighter_gets_the_code_between_the_fences_and_the_language_as_written() {
    let t = texts("Intro\n\n```{.Python} extra\nx = 1\n\ny = 2\n```\n");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].lang.as_deref(), Some("{.Python}"), "row 88: the word reaches the highlighter unchanged");
    assert_eq!(t[0].text, "x = 1\n\ny = 2");
    let t = texts("~~~ Rust\nfn a() {}\n~~~");
    assert_eq!((t[0].lang.as_deref(), t[0].text.as_str()), (Some("Rust"), "fn a() {}"));
    let t = texts("```\nplain\n```");
    assert_eq!((t[0].lang.as_deref(), t[0].text.as_str()), (None, "plain"));
    let t = texts("    indented code\n");
    assert_eq!(t[0].lang, None);
    assert!(t[0].text.ends_with("indented code"));
    // An unclosed fence: everything after it is code.
    let t = texts("```sh\necho a\necho b");
    assert_eq!(t[0].text, "echo a\necho b");
    // CRLF line ends don't reach the highlighter.
    let t = texts("```go\r\nfunc a() {}\r\nvar b\r\n```\r\n");
    assert_eq!(t[0].text, "func a() {}\nvar b");
}

#[test]
fn code_in_a_quote_or_a_list_reaches_the_highlighter_without_its_prefix_and_maps_back() {
    let doc = "> ```rust\n> fn x() {}\n> let y = 12;\n> ```\n";
    let t = texts(doc);
    assert_eq!((t[0].lang.as_deref(), t[0].text.as_str()), (Some("rust"), "fn x() {}\nlet y = 12;"));
    let mut spans = Vec::new();
    t[0].map_back(&Fake::classes(&t[0].text), &mut spans);
    assert_eq!(shown(doc, 0, &spans), vec![s("fn", CodeClass::Keyword), s("let", CodeClass::Keyword), s("12", CodeClass::Number)]);

    let doc = "- item\n\n  ```py\n  x = \"a\n  b\" + 3\n  ```\n- next\n";
    let t = texts(doc);
    assert_eq!((t[0].lang.as_deref(), t[0].text.as_str()), (Some("py"), "x = \"a\nb\" + 3"));
    let mut spans = Vec::new();
    // A span across a line end (a string over two lines) is cut at it: the prefix between stays uncoloured.
    t[0].map_back(&[(4..9, CodeClass::String)], &mut spans);
    assert_eq!(shown(doc, 0, &spans), vec![s("\"a", CodeClass::String), s("b\"", CodeClass::String)]);
}

#[test]
fn a_list_with_two_code_blocks_gives_two_texts_in_order() {
    let t = texts("- ```sh\n  ls\n  ```\n- ```go\n  var x\n  ```\n");
    let got: Vec<(Option<&str>, &str)> = t.iter().map(|c| (c.lang.as_deref(), c.text.as_str())).collect();
    assert_eq!(got, vec![(Some("sh"), "ls"), (Some("go"), "var x")]);
}

/// The block holding `pos` in `syntax`, with its start.
fn block_at(syntax: &Syntax, pos: usize) -> (usize, &TopBlock) {
    let (_, start, block) = syntax.block_at(pos).unwrap();
    (start, block)
}

/// Runs every queued block through `fake` and lands the results, as the background task does: each is taken.
fn land(h: &mut Highlights, fake: &Fake) {
    let cache = h.texts.clone();
    for r in std::mem::take(&mut h.queue) {
        h.in_flight.insert(r.id);
        let spans = highlight_block(fake, &cache, &r.doc, r.start, &r.block);
        h.landed(h.generation, r.id, r.key, spans);
        assert!(!h.in_flight.contains(&r.id) && h.results.contains_key(&r.key), "taken");
    }
}

/// Sends the one queued block through `fake` and lands its result: whether the block may look different.
fn land_one(h: &mut Highlights, fake: &Fake) -> bool {
    let r = h.queue.pop().expect("a block queued");
    assert!(h.queue.is_empty());
    h.in_flight.insert(r.id);
    let spans = highlight_block(fake, &h.texts.clone(), &r.doc, r.start, &r.block);
    h.landed(h.generation, r.id, r.key, spans)
}

#[test]
fn a_result_changes_the_block_only_if_it_or_the_block_has_classes() {
    let fake = Arc::new(Fake::default());
    // A list without code goes to the highlighter (it could hold a fence) and comes back as it went.
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let text = Text::from("- one\n- two\n");
    let syntax = Syntax::parse(&text);
    let (start, list) = block_at(&syntax, 0);
    assert_eq!(h.spans_for(&text, start, list), None);
    assert!(!land_one(&mut h, &fake), "nothing shown, nothing to show");
    assert_eq!(h.spans_for(&text, start, list), None);
    assert!(h.queue.is_empty(), "the result is kept");

    // A fence in a list gets its classes, and loses them when its code has none.
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let doc = "- ```\n  let 1\n  ```\n";
    let text = Text::from(doc);
    let syntax = Syntax::parse(&text);
    let (start, list) = block_at(&syntax, 0);
    h.spans_for(&text, start, list);
    assert!(land_one(&mut h, &fake), "classes to show");
    assert!(h.spans_for(&text, start, list).is_some());
    let at = doc.find("let 1").unwrap();
    let changes = ChangeSet::of([Edit::replace(at..at + "let 1".len(), "x")], text.len());
    let next = changes.apply(&text);
    let next_syntax = syntax.update(&text, &next, &changes);
    h.map(&syntax, &next_syntax, changes.desc());
    let (start, list) = block_at(&next_syntax, 0);
    assert_eq!(h.spans_for(&next, start, list), None, "the old classes, mapped: none left on `x`");
    // What's shown is mapped from before; with none left the block shows none, as its result will.
    assert!(!land_one(&mut h, &fake));

    let changes = ChangeSet::of([Edit::insert(at, "let ")], next.len());
    let third = changes.apply(&next);
    let third_syntax = next_syntax.update(&next, &third, &changes);
    h.map(&next_syntax, &third_syntax, changes.desc());
    let (start, list) = block_at(&third_syntax, 0);
    h.spans_for(&third, start, list);
    assert!(land_one(&mut h, &fake), "`let` is a keyword again");
}

#[test]
fn a_block_shows_plain_until_its_result_lands_and_then_its_classes() {
    let fake = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let doc = "Para 7\n\n```rust\nlet a = \"s\";\n```\n";
    let text = Text::from(doc);
    let syntax = Syntax::parse(&text);
    let (start, para) = block_at(&syntax, 0);
    assert_eq!(h.spans_for(&text, start, para), None, "a paragraph has no code");
    let (start, code) = block_at(&syntax, doc.find("let").unwrap());
    assert_eq!(h.spans_for(&text, start, code), None, "plain until the result lands");
    assert_eq!(h.queue.len(), 1);
    h.spans_for(&text, start, code);
    assert_eq!(h.queue.len(), 1, "a block waiting for its result is queued once");
    land(&mut h, &fake);
    let spans = h.spans_for(&text, start, code).unwrap();
    assert_eq!(shown(doc, start, &spans), vec![s("let", CodeClass::Keyword), s("\"s\"", CodeClass::String)]);
    assert!(h.queue.is_empty());
    assert_eq!(fake.calls.lock().unwrap()[0].0.as_deref(), Some("rust"));
}

#[test]
fn classes_map_through_an_edit_until_the_new_result_lands() {
    let fake = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let doc = "Para\n\n```\nlet n = 42\nfn f\n```\n";
    let text = Text::from(doc);
    let syntax = Syntax::parse(&text);
    let (start, code) = block_at(&syntax, doc.find("let").unwrap());
    h.spans_for(&text, start, code);
    land(&mut h, &fake);
    h.spans_for(&text, start, code).unwrap();

    // Type "xy " at the start of the code's first line.
    let at = doc.find("let").unwrap();
    let changes = ChangeSet::of([Edit::insert(at, "xy ")], text.len());
    let new_text = changes.apply(&text);
    let new_syntax = syntax.update(&text, &new_text, &changes);
    h.map(&syntax, &new_syntax, changes.desc());
    let new_doc = new_text.to_string();
    let (start, code) = block_at(&new_syntax, at);
    let spans = h.spans_for(&new_text, start, code).expect("the old classes, mapped");
    assert_eq!(shown(&new_doc, start, &spans), vec![s("let", CodeClass::Keyword), s("42", CodeClass::Number), s("fn", CodeClass::Keyword)]);
    assert_eq!(h.queue.len(), 1, "the new text is queued");
    land(&mut h, &fake);
    let spans = h.spans_for(&new_text, start, code).unwrap();
    assert_eq!(
        shown(&new_doc, start, &spans),
        vec![s("let", CodeClass::Keyword), s("42", CodeClass::Number), s("fn", CodeClass::Keyword)],
        "and then the new result"
    );

    // An edit in another block leaves the code's classes as they are: no new request.
    let calls = fake.calls.lock().unwrap().len();
    let changes = ChangeSet::of([Edit::insert(0, "More ")], new_text.len());
    let third = changes.apply(&new_text);
    let third_syntax = new_syntax.update(&new_text, &third, &changes);
    h.map(&new_syntax, &third_syntax, changes.desc());
    let (start, code) = block_at(&third_syntax, third.to_string().find("let").unwrap());
    let spans = h.spans_for(&third, start, code).unwrap();
    assert_eq!(shown(&third.to_string(), start, &spans)[0], s("let", CodeClass::Keyword));
    assert!(h.queue.is_empty());
    assert_eq!(fake.calls.lock().unwrap().len(), calls);
}

#[test]
fn a_deletion_drops_the_classes_it_took_and_a_text_that_comes_back_needs_no_second_run() {
    let fake = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let doc = "```\nlet 1 2\n```\n";
    let text = Text::from(doc);
    let syntax = Syntax::parse(&text);
    let (start, code) = block_at(&syntax, 5);
    h.spans_for(&text, start, code);
    land(&mut h, &fake);
    h.spans_for(&text, start, code).unwrap();
    let at = doc.find("1 ").unwrap();
    let changes = ChangeSet::of([Edit::delete(at..at + 2)], text.len());
    let new_text = changes.apply(&text);
    let new_syntax = syntax.update(&text, &new_text, &changes);
    h.map(&syntax, &new_syntax, changes.desc());
    let (start, code) = block_at(&new_syntax, 5);
    let spans = h.spans_for(&new_text, start, code).unwrap();
    assert_eq!(shown(&new_text.to_string(), start, &spans), vec![s("let", CodeClass::Keyword), s("2", CodeClass::Number)]);
    // Undo: the old text's result is still known.
    let undo = changes.invert(&text);
    let back = undo.apply(&new_text);
    let back_syntax = new_syntax.update(&new_text, &back, &undo);
    h.map(&new_syntax, &back_syntax, undo.desc());
    h.queue.clear();
    let (start, code) = block_at(&back_syntax, 5);
    let spans = h.spans_for(&back, start, code).unwrap();
    assert_eq!(shown(doc, start, &spans).len(), 3);
    assert!(h.queue.is_empty(), "known by its text: no second run");
}

#[test]
fn whatever_the_highlighter_returns_layout_gets_sorted_disjoint_classes() {
    let got = tidy(vec![
        (5..9, CodeClass::String),
        (0..3, CodeClass::Keyword),
        (2..6, CodeClass::Number),
        (7..7, CodeClass::Type),
        (10..12, CodeClass::Plain),
    ]);
    assert_eq!(got, vec![(0..3, CodeClass::Keyword), (3..6, CodeClass::Number), (6..9, CodeClass::String)]);
}

#[test]
fn the_ui_thread_reads_none_of_a_huge_blocks_text() {
    // 1 MB of code in one fence: gathering its text takes far longer than this test allows 100 `spans_for` calls.
    let doc = format!("```rust\n{}```\n", "let total = items.iter().map(|x| x.len()).sum(); // 42\n".repeat(20_000));
    let text = Text::from(doc.as_str());
    let syntax = Syntax::parse(&text);
    let (start, code) = block_at(&syntax, 10);
    let mut h = Highlights { highlighter: Some(Arc::new(Fake::default())), ..Highlights::default() };
    let started = std::time::Instant::now();
    for _ in 0..100 {
        assert_eq!(h.spans_for(&text, start, code), None);
    }
    let elapsed = started.elapsed();
    assert_eq!(h.queue.len(), 1);
    assert!(elapsed < std::time::Duration::from_millis(20), "100 calls took {elapsed:?}: the block's text was read");
    // And the text is gathered where the request is served.
    let r = &h.queue[0];
    assert_eq!(code_texts(&r.doc, r.start, &r.block)[0].text.len(), doc.len() - "```rust\n```\n".len() - 1);
}

#[test]
fn a_block_with_a_result_on_its_way_waits_and_then_goes_once_with_its_latest_text() {
    let fake = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let mut text = Text::from("```\nlet a\n```\n");
    let mut syntax = Syntax::parse(&text);
    let (start, code) = block_at(&syntax, 5);
    h.spans_for(&text, start, code);
    let sent = h.queue.pop().unwrap();
    h.in_flight.insert(sent.id);
    // Two keystrokes while it's out: one request, the latest.
    for typed in ["1", "2"] {
        let at = text.len() - "\n```\n".len();
        let changes = ChangeSet::of([Edit::insert(at, typed)], text.len());
        let next = changes.apply(&text);
        let next_syntax = syntax.update(&text, &next, &changes);
        h.map(&syntax, &next_syntax, changes.desc());
        (text, syntax) = (next, next_syntax);
        let (start, code) = block_at(&syntax, 5);
        h.spans_for(&text, start, code);
    }
    assert_eq!(h.queue.len(), 1);
    let r = &h.queue[0];
    assert_eq!(code_texts(&r.doc, r.start, &r.block)[0].text, "let a12");
    // The first result lands for the text it was asked for; the block, edited since, doesn't show it.
    let spans = highlight_block(&*fake, &h.texts.clone(), &sent.doc, sent.start, &sent.block);
    assert!(h.landed(h.generation, sent.id, sent.key, spans));
    assert!(h.in_flight.is_empty());
    land(&mut h, &fake);
    let (start, code) = block_at(&syntax, 5);
    let spans = h.spans_for(&text, start, code).unwrap();
    assert_eq!(shown(&text.to_string(), start, &spans), vec![s("let", CodeClass::Keyword)]);
}

#[test]
fn a_result_from_a_replaced_highlighter_or_document_is_dropped() {
    let old = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(old.clone()), ..Highlights::default() };
    let text = Text::from("```\nlet 7\n```\n");
    let syntax = Syntax::parse(&text);
    let (start, code) = block_at(&syntax, 5);
    h.spans_for(&text, start, code);
    let sent = h.queue.pop().unwrap();
    let asked_under = h.generation;
    let late = highlight_block(&*old, &h.texts.clone(), &sent.doc, sent.start, &sent.block);

    // A new highlighter that colours nothing: the old one's late result must not show as its.
    h = h.replaced(Some(Arc::new(Plain)));
    assert!(!h.landed(asked_under, sent.id, sent.key, late.clone()));
    assert_eq!(h.spans_for(&text, start, code), None);
    // Nor after a new document.
    let asked_under = h.generation;
    h.clear();
    assert!(!h.landed(asked_under, sent.id, sent.key, late));
    assert!(h.results.is_empty());
}

/// A highlighter that colours nothing.
struct Plain;

impl Highlighter for Plain {
    fn highlight(&self, _: Option<&str>, _: &str) -> Vec<(Range<usize>, CodeClass)> {
        Vec::new()
    }
}

#[test]
fn an_edit_in_one_fence_of_a_list_sends_only_that_fence_to_the_highlighter() {
    let fake = Arc::new(Fake::default());
    let mut h = Highlights { highlighter: Some(fake.clone()), ..Highlights::default() };
    let doc = "- ```sh\n  let 1\n  ```\n- ```go\n  let 2\n  ```\n";
    let text = Text::from(doc);
    let syntax = Syntax::parse(&text);
    let (start, list) = block_at(&syntax, 0);
    h.spans_for(&text, start, list);
    land(&mut h, &fake);
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    let at = doc.find("let 2").unwrap();
    let changes = ChangeSet::of([Edit::insert(at, "x ")], text.len());
    let next = changes.apply(&text);
    let next_syntax = syntax.update(&text, &next, &changes);
    h.map(&syntax, &next_syntax, changes.desc());
    let (start, list) = block_at(&next_syntax, 0);
    h.spans_for(&next, start, list);
    land(&mut h, &fake);
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 3, "the unchanged fence's result is known by its text");
    assert_eq!(calls[2].1, "x let 2");
    drop(calls);
    let spans = h.spans_for(&next, start, list).unwrap();
    assert_eq!(shown(&next.to_string(), start, &spans).len(), 4);
}

#[test]
fn the_fence_word_is_the_info_strings_first_word() {
    assert_eq!(fence_language("```rust title=\"a\""), Some("rust"));
    assert_eq!(fence_language("  ~~~~ C++"), Some("C++"));
    assert_eq!(fence_language("```"), None);
    assert_eq!(fence_language("```   "), None);
}

#[cfg(target_os = "macos")]
mod flows {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use pile_markdown::{Assoc, Selection};

    use super::*;
    use crate::tests::Harness;

    /// Frames until no text waits for the highlighter.
    fn settle(h: &mut Harness) {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            h.frame();
            if h.read(|ed| ed.highlights.queue.is_empty() && ed.highlights.in_flight.is_empty()) {
                h.frame();
                return;
            }
            assert!(Instant::now() < until, "the highlighter never answered");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn with_fake(doc: &str) -> (Harness, Arc<Fake>) {
        let mut h = Harness::new(doc, 600., 600.);
        let fake = Arc::new(Fake::default());
        let dyn_fake: Arc<dyn Highlighter> = fake.clone();
        h.update(|ed, cx| ed.set_highlighter(Some(dyn_fake), cx));
        settle(&mut h);
        (h, fake)
    }

    /// `f` on the editor, then one frame drawn, without running the executors: what shows before any task runs.
    fn draw_after(h: &mut Harness, f: impl FnOnce(&mut MarkdownEditor, &mut Context<MarkdownEditor>)) {
        h.with_window(|ed, window, cx| {
            ed.update(cx, f);
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// The colour the unit holding `pos` shows the byte at `pos` in.
    fn colour_at(h: &mut Harness, pos: usize) -> Hsla {
        h.read(|ed| {
            let (i, start, _) = ed.state().syntax().block_at(pos).unwrap();
            let layout = ed.view.laid.get(&i).expect("laid out").clone();
            let k = layout.plan.unit_at(pos - start);
            let unit = layout.slots[k].unit.clone().expect("unit laid out");
            let display = unit.display.to_display(pos - start - layout.plan.units[k].src.start, crate::conceal::Bias::Right);
            unit.text_colours().iter().rev().find(|(r, _)| r.contains(&display)).map(|(_, c)| *c).expect("a run")
        })
    }

    #[test]
    fn classes_reach_the_code_runs_from_a_highlighter_run_outside_the_frame() {
        let doc = "Text 12\n\n```rust\nlet n = 12;\n```\n";
        let mut h = Harness::new(doc, 600., 600.);
        let fake = Arc::new(Fake::default());
        let dyn_fake: Arc<dyn Highlighter> = fake.clone();
        draw_after(&mut h, |ed, cx| ed.set_highlighter(Some(dyn_fake), cx));
        let style = h.read(|ed| ed.style.clone());
        assert!(fake.calls.lock().unwrap().is_empty(), "the frame only sends the text to the background executor");
        assert_eq!(h.read(|ed| ed.highlights.in_flight.len()), 1);
        assert_eq!(colour_at(&mut h, doc.find("let").unwrap()), style.code_text, "plain until the result lands");
        settle(&mut h);
        assert_eq!(colour_at(&mut h, doc.find("let").unwrap()), style.code_classes[CodeClass::Keyword as usize]);
        assert_eq!(colour_at(&mut h, doc.rfind("12").unwrap()), style.code_classes[CodeClass::Number as usize]);
        assert_eq!(colour_at(&mut h, doc.find("n =").unwrap()), style.code_text, "uncovered bytes are plain code");
        assert_eq!(colour_at(&mut h, doc.find("12").unwrap()), style.text, "prose is never sent");
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_result_reshapes_only_the_edited_blocks_changed_units() {
        let code = |name: &str| format!("```rust\nlet {name} = 1;\nlet b = 2;\nlet c = 3;\n```\n\n");
        let doc = format!("{}{}Para\n", code("a"), code("z"));
        let (mut h, fake) = with_fake(&doc);
        let at = doc.find("let a").unwrap() + 4;
        h.select(Selection::cursor(at));
        settle(&mut h);
        let calls = fake.calls.lock().unwrap().len();
        let before = h.read(|ed| ed.shaped_units());
        h.update(|ed, cx| {
            ed.type_text("9 ", cx);
        });
        settle(&mut h);
        let shaped = h.read(|ed| ed.shaped_units()) - before;
        assert_eq!(fake.calls.lock().unwrap().len(), calls + 1, "only the edited block goes to the highlighter");
        assert!(shaped <= 2, "{shaped} units shaped: the typed line, then that line again if its classes changed");
        let style = h.read(|ed| ed.style.clone());
        let nine = h.text().find("9 a").unwrap();
        assert_eq!(colour_at(&mut h, nine), style.code_classes[CodeClass::Number as usize]);
    }

    #[test]
    fn a_keystroke_in_a_list_or_quote_without_code_draws_one_frame() {
        // Either could hold a fence, so each keystroke sends the block to the highlighter; with no code its result
        // is empty, and the block looks as it did: no second, identical frame.
        for doc in ["Text\n\n- one\n- two\n", "Text\n\n> one\n> two\n"] {
            let (mut h, _) = with_fake(doc);
            h.select(Selection::cursor(doc.len() - 1));
            settle(&mut h);
            let notified = Rc::new(Cell::new(0));
            let count = notified.clone();
            let _watch = h.with_window(|ed, _, cx| cx.observe(ed, move |_, _| count.set(count.get() + 1)));
            draw_after(&mut h, |ed, cx| {
                ed.type_text("s", cx);
            });
            assert_eq!(h.read(|ed| ed.highlights.in_flight.len()), 1, "{doc:?}: the block went to the highlighter");
            settle(&mut h);
            assert!(h.text().contains("twos"));
            assert_eq!(notified.get(), 1, "{doc:?}: the keystroke's frame, and none for its result");
        }
    }

    #[test]
    fn typing_in_code_keeps_its_classes_while_the_new_result_is_on_its_way() {
        let doc = "```rust\nlet x = 5;\n```\n";
        let (mut h, fake) = with_fake(doc);
        let style = h.read(|ed| ed.style.clone());
        h.select(Selection::cursor(doc.find("let").unwrap()));
        let calls = fake.calls.lock().unwrap().len();
        draw_after(&mut h, |ed, cx| {
            ed.type_text("q ", cx);
        });
        // The frame after the keystroke, before the new result: the old classes, moved by what was typed.
        assert_eq!(fake.calls.lock().unwrap().len(), calls);
        let five = h.text().find('5').unwrap();
        assert_eq!(colour_at(&mut h, five), style.code_classes[CodeClass::Number as usize]);
        let at = h.text().find("let").unwrap();
        assert_eq!(colour_at(&mut h, at), style.code_classes[CodeClass::Keyword as usize]);
        settle(&mut h);
        assert_eq!(fake.calls.lock().unwrap().len(), calls + 1);
        assert_eq!(colour_at(&mut h, five), style.code_classes[CodeClass::Number as usize]);
    }

    #[test]
    fn the_language_label_shows_while_the_caret_is_in_the_card() {
        let doc = "Text\n\n```Rust\nlet x = 1;\n```\n\n- item\n\n  ```Python\n  y = 2\n  ```\n";
        let (mut h, _) = with_fake(doc);
        let label = |h: &mut Harness, at: &str| {
            h.read(|ed| {
                let (_, start, block) = ed.state().syntax().block_at(doc.find(at).unwrap()).unwrap();
                label_for(ed.text(), start, block, &ed.reveal, ed.state().selection(), ed.display_transform()).map(|(l, _)| l)
            })
        };
        h.select(Selection::cursor(0));
        assert_eq!(label(&mut h, "let"), None);
        h.select(Selection::cursor(doc.find("x =").unwrap()));
        assert_eq!(label(&mut h, "let").as_deref(), Some("Rust"), "the word as written");
        let _ = h.caret(doc.find("x =").unwrap(), Assoc::After);
        // A fence in a list item shows its own.
        h.select(Selection::cursor(doc.find("y =").unwrap()));
        assert_eq!(label(&mut h, "y =").as_deref(), Some("Python"));
        // Private mode (D25): the label goes through the display transform, as the text does.
        let transform: crate::DisplayTransform = std::rc::Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
        h.update(|ed, cx| ed.set_display_transform(Some(transform), cx));
        assert_eq!(label(&mut h, "y =").as_deref(), Some("xxxxxx"));
    }
}
