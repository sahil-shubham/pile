//! How indented text looks: the guides beside nested list items, and wrapped items hanging under
//! their text.

use gpui_kit::base::input::indent_guide_depths;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use pile::pad::Pad;
use pile_core::PileDir;

/// The note from the screenshot: a heading, a list nested two deep, then the blank lines at the
/// end of the page. Guides follow the list and stop where it ends.
#[test]
fn guides_stop_where_the_indented_block_ends() {
    let lines = [
        "#### Work Stuff",
        "- Bio-Hackathon -",
        "  - [x] Meeting with Julia and Atul",
        "  - [ ] Setup IaC around moving data",
        "    - [ ] Access logs monitoring prioritized",
        "  - [ ] See the setup of sub-accounts",
        "    - [ ] For now only s3 and budget policies",
        "",
        "",
        "",
    ];
    let indents: Vec<Option<usize>> = lines
        .iter()
        .map(|l| (!l.trim().is_empty()).then(|| l.len() - l.trim_start().len()))
        .collect();
    assert_eq!(
        indent_guide_depths(&indents, 0, 0),
        [0, 0, 2, 2, 4, 2, 4, 0, 0, 0],
        "nothing runs on through the blank lines at the end"
    );

    // A blank line inside the list keeps the guides both sides share.
    let inside = [Some(2), None, Some(4), None, Some(2), None, Some(0)];
    assert_eq!(indent_guide_depths(&inside, 0, 0), [2, 2, 4, 2, 2, 0, 0]);

    // Blank lines at the top or bottom of the view look at the lines above and below it.
    assert_eq!(indent_guide_depths(&[None, Some(4)], 2, 0), [2, 4]);
    assert_eq!(indent_guide_depths(&[Some(4), None], 0, 4), [4, 4]);
    assert_eq!(indent_guide_depths(&[None, None], 6, 2), [2, 2]);
}

fn launch(cx: &mut TestAppContext, pile: &PileDir) -> (AnyWindowHandle, Entity<Pad>) {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    (main.window, main.pad)
}

/// A list item too long for one row continues under its text, past `- [ ] `, not under the dash.
#[gpui_kit::test]
fn a_wrapped_list_item_hangs_under_its_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    std::fs::create_dir_all(pile.root()).unwrap();
    let (window, pad) = launch(cx, &pile);

    let words = "setup the access logs and the budget policies for every sub-account ".repeat(6);
    let item = format!("  - [ ] {words}");
    cx.simulate_input(window, &item);
    cx.run_until_parked();

    let bounds = |offset: usize, cx: &mut TestAppContext| {
        cx.update(|cx| pad.read(cx).bounds_at(offset, cx))
            .expect("laid out")
    };
    let text_start = bounds("  - [ ] ".len(), cx);
    let first_row = text_start.top();
    // The first character drawn on a lower row is where the item continues.
    let continued = (text_start.left() > gpui_kit::px(0.))
        .then(|| {
            (1..item.len())
                .filter(|&i| item.is_char_boundary(i))
                .find(|&i| bounds(i, cx).top() > first_row)
        })
        .flatten()
        .expect("the item wraps");
    // Within float rounding of the layout's positions (pile-editor's rows are placed in f32).
    let (row, text) = (bounds(continued, cx).left(), text_start.left());
    assert!(
        (f32::from(row) - f32::from(text)).abs() < 0.01,
        "the second row starts under the item's text: {row:?} vs {text:?}"
    );
}
