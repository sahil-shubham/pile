//! D15's table test (`e3/interaction.md` §5.4): the keymap against AppKit's decoded `StandardKeyBinding.dict`,
//! the menu keys and Typora's keys, and each action against the command it should run.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{KeyContext, Keymap, Keystroke};
use pile_markdown::{Config, EditorState, SelRange, Selection, Text};

use super::*;

/// `plutil -convert json -r` of `/System/Library/Frameworks/AppKit.framework/Resources/StandardKeyBinding.dict`,
/// macOS 27.0.1.
const DICT: &str = include_str!("StandardKeyBinding.json");
const DICT_PATH: &str = "/System/Library/Frameworks/AppKit.framework/Resources/StandardKeyBinding.dict";

/// Selector sequences bound as one action, named for what they do.
const COMPOSED: &[(&[&str], &str)] = &[
    (&["moveBackward:", "moveToBeginningOfParagraph:"], "MoveParagraphBackward"),
    (&["moveForward:", "moveToEndOfParagraph:"], "MoveParagraphForward"),
    (&["insertNewlineIgnoringFieldEditor:", "moveBackward:"], "SplitLine"),
];

/// Dict selectors the editor leaves unbound, and why.
const NOT_BOUND: &[(&str, &str)] = &[
    ("selectNextKeyView:", "the key-view loop is the host's focus"),
    ("selectPreviousKeyView:", "the key-view loop is the host's focus"),
    ("cancelOperation:", "Esc and ⌘. are the host's (Vim, pile's StopAnswer)"),
    ("complete:", "no completion in the editor; pile's [[ list is the host's"),
    ("delete:", "the Clear key, which GPUI has no key name for"),
    ("cycleToNextInputScript:", "the system's input sources"),
    ("cycleToNextInputKeyboardLayout:", "the system's input sources"),
    ("togglePlatformInputSystem:", "the system's input sources"),
    ("makeTextWritingDirectionNatural:", "bidi is E8, and Markdown can't store a direction"),
    ("makeTextWritingDirectionLeftToRight:", "bidi is E8, and Markdown can't store a direction"),
    ("makeTextWritingDirectionRightToLeft:", "bidi is E8, and Markdown can't store a direction"),
    ("insertRightToLeftSlash:", "bidi is E8"),
];

/// Dict keys a Typora key takes, as in Typora, where the menu key equivalent wins: (key, selector, action).
const OVERRIDDEN: &[(&str, &str, &str)] = &[
    ("ctrl-cmd-down", "makeBaseWritingDirectionNatural:", "MoveRowDown"),
    ("ctrl-cmd-left", "makeBaseWritingDirectionRightToLeft:", "MoveColumnLeft"),
    ("ctrl-cmd-right", "makeBaseWritingDirectionLeftToRight:", "MoveColumnRight"),
];

/// `NSResponder`'s standard menu keys, which aren't in the dict.
const MENU_KEYS: &[(&str, &str)] = &[
    ("cmd-a", "SelectAll"),
    ("cmd-c", "Copy"),
    ("cmd-x", "Cut"),
    ("cmd-v", "Paste"),
    ("cmd-shift-v", "PasteAsPlainText"),
    ("cmd-z", "Undo"),
    ("cmd-shift-z", "Redo"),
];

/// Typora's keys (`research/typora/style.md` §8), outside the dict.
const TYPORA_KEYS: &[(&str, &str)] = &[
    ("cmd-b", "Strong"),
    ("cmd-i", "Emphasis"),
    ("ctrl-`", "InlineCode"),
    ("ctrl-~", "Strike"),
    ("cmd-k", "Hyperlink"),
    ("cmd-0", "Paragraph"),
    ("cmd-1", "Heading1"),
    ("cmd-2", "Heading2"),
    ("cmd-3", "Heading3"),
    ("cmd-4", "Heading4"),
    ("cmd-5", "Heading5"),
    ("cmd-6", "Heading6"),
    ("cmd-=", "IncreaseHeadingLevel"),
    ("cmd--", "DecreaseHeadingLevel"),
    ("cmd-]", "Indent"),
    ("cmd-[", "Outdent"),
    ("cmd-enter", "AddRowBelow"),
    ("cmd-shift-backspace", "DeleteRow"),
    ("alt-cmd-t", "InsertTable"),
    ("ctrl-cmd-up", "MoveRowUp"),
    ("ctrl-x", "ToggleTaskStatus"),
    ("cmd-d", "SelectWord"),
    ("cmd-l", "SelectLine"),
    ("cmd-j", "JumpToSelection"),
    ("shift-enter", "InsertLineBreak"),
];

/// Typora's keys left unbound (the module's doc says why), so a host binding or nothing happens.
const NOT_BUILT: &[(&str, &str)] = &[
    ("cmd-\\", "Clear Format"),
    ("cmd-e", "Select Styled Scope"),
    ("alt-cmd-p", "Select Paragraph/Block"),
    ("cmd-shift-d", "Delete Word"),
    ("alt-shift-cmd-l", "Delete Line/Sentence"),
    ("alt-shift-cmd-e", "Delete Styled Scope"),
    ("alt-shift-cmd-p", "Delete Paragraph/Block"),
    ("alt-cmd-c", "Code Fences"),
    ("alt-cmd-q", "Quote"),
    ("alt-cmd-o", "Ordered List"),
    ("alt-cmd-u", "Unordered List"),
    ("alt-cmd-x", "Task List"),
    ("alt-cmd--", "Horizontal Line"),
    ("ctrl-cmd-i", "Insert Image"),
    ("alt-cmd-l", "Link Reference"),
    ("alt-cmd-r", "Footnote"),
    ("ctrl--", "Comment"),
    ("cmd-u", "Underline"),
    ("alt-cmd-b", "Math Block"),
    ("cmd-shift-h", "Highlight"),
];

/// The dict's entries other than `noop:`, as (key, selectors).
fn dict() -> Vec<(String, Vec<String>)> {
    let json: BTreeMap<String, serde_json::Value> = serde_json::from_str(DICT).unwrap();
    json.into_iter()
        .filter_map(|(key, value)| {
            let selectors: Vec<String> = match value {
                serde_json::Value::String(s) => vec![s],
                serde_json::Value::Array(a) => a.into_iter().map(|v| v.as_str().unwrap().to_string()).collect(),
                other => panic!("{key:?}: {other}"),
            };
            (selectors != ["noop:"]).then_some((key, selectors))
        })
        .collect()
}

/// A dict key in GPUI's keystroke syntax (`e3/interaction.md` §5.1), or `None` where GPUI has no key name.
/// Prefixes: `^` ⌃, `~` ⌥, `$` ⇧, `@` ⌘, `#` keypad (which GPUI doesn't tell apart); an uppercase letter after
/// `^` is ⌃⇧. Control characters are the keys that type them: `\x08` is ⌃H, `\x19` ⇧⇥, `\x03` keypad Enter.
fn dict_key_to_gpui(key: &str) -> Option<String> {
    let chars: Vec<char> = key.chars().collect();
    let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
    let mut i = 0;
    while i + 1 < chars.len() {
        match chars[i] {
            '^' => ctrl = true,
            '~' => alt = true,
            '$' => shift = true,
            '@' => cmd = true,
            '#' => {}
            _ => break,
        }
        i += 1;
    }
    let [c] = chars[i..] else { return None };
    let name = match c {
        '\u{f700}' => "up".into(),
        '\u{f701}' => "down".into(),
        '\u{f702}' => "left".into(),
        '\u{f703}' => "right".into(),
        '\u{f708}' => "f5".into(),
        '\u{f728}' => "delete".into(),
        '\u{f729}' => "home".into(),
        '\u{f72b}' => "end".into(),
        '\u{f72c}' => "pageup".into(),
        '\u{f72d}' => "pagedown".into(),
        '\x7f' => "backspace".into(),
        '\x08' => {
            ctrl = true;
            "h".into()
        }
        '\r' | '\n' | '\x03' => "enter".into(),
        '\t' => "tab".into(),
        '\x19' => {
            shift = true;
            "tab".into()
        }
        '\x1b' => "escape".into(),
        ' ' => "space".into(),
        c if ctrl && c.is_ascii_uppercase() => {
            shift = true;
            c.to_ascii_lowercase().to_string()
        }
        c if c.is_ascii_graphic() => c.to_string(),
        _ => return None,
    };
    let mods = [(ctrl, "ctrl-"), (alt, "alt-"), (shift, "shift-"), (cmd, "cmd-")];
    Some(mods.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect::<String>() + &name)
}

/// The action AppKit's selectors name: `moveWordLeft:` → `MoveWordLeft`, a sequence by [`COMPOSED`].
fn action_name(selectors: &[String]) -> String {
    if let [selector] = selectors {
        let name = selector.strip_suffix(':').unwrap();
        return name[..1].to_ascii_uppercase() + &name[1..];
    }
    let composed = COMPOSED.iter().find(|(s, _)| s.iter().eq(selectors.iter())).unwrap_or_else(|| panic!("{selectors:?} isn't in COMPOSED"));
    composed.1.to_string()
}

/// A keystroke as one normalised string, so `ctrl-cmd-up` and `cmd-ctrl-up` compare equal.
fn norm(k: &Keystroke) -> String {
    let m = &k.modifiers;
    let mods = [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-"), (m.function, "fn-")];
    mods.iter().filter(|(on, _)| *on).map(|(_, s)| *s).collect::<String>() + &k.key
}

fn name_of(binding: &KeyBinding) -> &'static str {
    let name = binding.action().name();
    name.strip_prefix("markdown_editor::").unwrap_or(name)
}

/// The action bound to `key` in the editor's context, if any; panics if two are.
fn bound(keymap: &Keymap, key: &str) -> Option<&'static str> {
    let keystroke = Keystroke::parse(key).unwrap();
    let (bindings, pending) = keymap.bindings_for_input(&[keystroke], &[KeyContext::parse(CONTEXT).unwrap()]);
    assert!(!pending, "{key}: no binding is a multi-key sequence");
    assert!(bindings.len() <= 1, "{key} is bound {} times", bindings.len());
    bindings.first().map(name_of)
}

/// Every key the editor should bind, with its action: the dict (minus [`NOT_BOUND`], with [`OVERRIDDEN`]), the
/// menu keys and Typora's.
fn expected() -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (key, selectors) in dict() {
        if selectors.len() == 1 && NOT_BOUND.iter().any(|(s, _)| *s == selectors[0]) {
            continue;
        }
        let gpui = dict_key_to_gpui(&key).unwrap_or_else(|| panic!("{key:?} → {selectors:?} has no GPUI key name"));
        let gpui = norm(&Keystroke::parse(&gpui).unwrap());
        let action = match OVERRIDDEN.iter().find(|(k, s, _)| norm(&Keystroke::parse(k).unwrap()) == gpui && selectors == [*s]) {
            Some((_, _, action)) => action.to_string(),
            None => action_name(&selectors),
        };
        // Several dict keys can be one GPUI key (`\r`, `\n` and keypad Enter); they must agree.
        if let Some(previous) = out.insert(gpui.clone(), action.clone()) {
            assert_eq!(previous, action, "{gpui}");
        }
    }
    for (key, action) in MENU_KEYS.iter().chain(TYPORA_KEYS) {
        let key = norm(&Keystroke::parse(key).unwrap());
        assert!(out.insert(key.clone(), action.to_string()).is_none(), "{key} is in the dict and another table");
    }
    out
}

#[test]
fn the_fixture_has_appkits_105_bindings() {
    let json: BTreeMap<String, serde_json::Value> = serde_json::from_str(DICT).unwrap();
    assert_eq!(json.len(), 233);
    assert_eq!(dict().len(), 105, "`infra.md` §3.1");
}

#[test]
fn dict_keys_decode_to_gpui_keystrokes() {
    let rows = [
        ("\u{f702}", Some("left")),
        ("$\u{f703}", Some("shift-right")),
        ("~$\u{f700}", Some("alt-shift-up")),
        ("@\u{f701}", Some("cmd-down")),
        ("@~^\u{f702}", Some("ctrl-alt-cmd-left")),
        ("^a", Some("ctrl-a")),
        ("^A", Some("ctrl-shift-a")),
        ("~^B", Some("ctrl-alt-shift-b")),
        ("\x7f", Some("backspace")),
        ("^\x7f", Some("ctrl-backspace")),
        ("\x08", Some("ctrl-h")),
        ("~\x08", Some("ctrl-alt-h")),
        ("\u{f728}", Some("delete")),
        ("\u{f729}", Some("home")),
        ("$\u{f72b}", Some("shift-end")),
        ("\u{f72c}", Some("pageup")),
        ("~\u{f72d}", Some("alt-pagedown")),
        ("\r", Some("enter")),
        ("\n", Some("enter")),
        ("\x03", Some("enter")),
        ("^\x03", Some("ctrl-enter")),
        ("\t", Some("tab")),
        ("\x19", Some("shift-tab")),
        ("^\x19", Some("ctrl-shift-tab")),
        ("\x1b", Some("escape")),
        ("~\x1b", Some("alt-escape")),
        ("\u{f708}", Some("f5")),
        ("@.", Some("cmd-.")),
        ("^\"", Some("ctrl-\"")),
        ("@~ ", Some("alt-cmd-space")),
        ("#\u{f702}", Some("left")),
        ("\u{f739}", None),
    ];
    for (key, gpui) in rows {
        assert_eq!(dict_key_to_gpui(key).as_deref(), gpui, "{key:?}");
    }
}

#[test]
fn every_dict_binding_is_bound() {
    let keymap = Keymap::new(key_bindings());
    for (key, selectors) in dict() {
        let not_bound = selectors.len() == 1 && NOT_BOUND.iter().any(|(s, _)| *s == selectors[0]);
        let Some(gpui) = dict_key_to_gpui(&key) else {
            assert!(not_bound, "{key:?} → {selectors:?}: no GPUI key name, so it must be in NOT_BOUND");
            continue;
        };
        let action = bound(&keymap, &gpui);
        if not_bound {
            assert_eq!(action, None, "{gpui} ({selectors:?}) should be left to the host or system");
            continue;
        }
        let want = OVERRIDDEN
            .iter()
            .find(|(k, s, _)| norm(&Keystroke::parse(k).unwrap()) == norm(&Keystroke::parse(&gpui).unwrap()) && selectors == [*s])
            .map_or_else(|| action_name(&selectors), |(_, _, a)| a.to_string());
        assert_eq!(action, Some(want.as_str()), "{gpui} ({key:?} → {selectors:?})");
    }
}

#[test]
fn every_editor_binding_is_known() {
    let expected = expected();
    let mut seen = HashSet::new();
    for binding in key_bindings() {
        let [keystroke] = binding.keystrokes() else { panic!("{} is a sequence", name_of(&binding)) };
        let key = norm(keystroke.inner());
        assert!(seen.insert(key.clone()), "{key} is bound twice");
        assert_eq!(expected.get(&key).map(String::as_str), Some(name_of(&binding)), "{key}: not in the dict, MENU_KEYS or TYPORA_KEYS");
    }
    let missing: Vec<_> = expected.keys().filter(|k| !seen.contains(*k)).collect();
    assert!(missing.is_empty(), "expected but unbound: {missing:?}");
}

#[test]
fn typoras_unbuilt_keys_are_unbound() {
    let keymap = Keymap::new(key_bindings());
    for (key, command) in NOT_BUILT {
        assert_eq!(bound(&keymap, key), None, "{key} ({command})");
    }
}

#[test]
fn no_printable_key_is_bound() {
    // D15: a key that types a character, alone or with ⇧ or ⌥, goes to the IME first; binding it would break that.
    for binding in key_bindings() {
        let k = binding.keystrokes()[0].inner();
        let printable = k.key == "space" || k.key.chars().count() == 1;
        assert!(!printable || k.modifiers.control || k.modifiers.platform, "{} is printable", norm(k));
    }
}

/// Actions with no key, for a host's menu to dispatch, by name.
fn unbound() -> Vec<(TypeId, &'static str)> {
    vec![(TypeId::of::<ResetColumnWidths>(), "ResetColumnWidths")]
}

#[test]
fn action_table_covers_every_action_once() {
    let table = action_table();
    let ids: HashSet<TypeId> = table.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), table.len(), "an action is in the table twice");
    let bound: HashSet<TypeId> = key_bindings().iter().map(|b| b.action().as_any().type_id()).collect();
    let unbound: HashSet<TypeId> = unbound().into_iter().map(|(id, _)| id).collect();
    assert!(bound.is_disjoint(&unbound), "a menu-only action has a key");
    assert_eq!(ids, &bound | &unbound, "every action has a key or is menu-only, and every bound action is in the table");
}

/// What each action must run. Layout and editor commands by value; pure ones by what they do to [`fixtures`].
fn wiring() -> Vec<(&'static str, Bound)> {
    use EditCommand as E;
    use LayoutCommand as L;
    vec![
        ("MoveLeft", Pure(commands::move_char_backward)),
        ("MoveRight", Pure(commands::move_char_forward)),
        ("MoveLeftAndModifySelection", Pure(commands::select_char_backward)),
        ("MoveRightAndModifySelection", Pure(commands::select_char_forward)),
        ("MoveBackward", Pure(commands::move_char_backward)),
        ("MoveForward", Pure(commands::move_char_forward)),
        ("MoveBackwardAndModifySelection", Pure(commands::select_char_backward)),
        ("MoveForwardAndModifySelection", Pure(commands::select_char_forward)),
        ("MoveUp", Layout(L::MoveVertically { up: true, select: false })),
        ("MoveDown", Layout(L::MoveVertically { up: false, select: false })),
        ("MoveUpAndModifySelection", Layout(L::MoveVertically { up: true, select: true })),
        ("MoveDownAndModifySelection", Layout(L::MoveVertically { up: false, select: true })),
        ("MoveWordLeft", Pure(commands::move_word_backward)),
        ("MoveWordRight", Pure(commands::move_word_forward)),
        ("MoveWordLeftAndModifySelection", Pure(commands::select_word_backward)),
        ("MoveWordRightAndModifySelection", Pure(commands::select_word_forward)),
        ("MoveWordBackward", Pure(commands::move_word_backward)),
        ("MoveWordForward", Pure(commands::move_word_forward)),
        ("MoveWordBackwardAndModifySelection", Pure(commands::select_word_backward)),
        ("MoveWordForwardAndModifySelection", Pure(commands::select_word_forward)),
        ("MoveParagraphBackward", Pure(|s| table::move_row(s, true).or_else(|| commands::move_paragraph_backward(s)))),
        ("MoveParagraphForward", Pure(|s| table::move_row(s, false).or_else(|| commands::move_paragraph_forward(s)))),
        ("MoveParagraphBackwardAndModifySelection", Pure(commands::select_paragraph_backward)),
        ("MoveParagraphForwardAndModifySelection", Pure(commands::select_paragraph_forward)),
        // ⌘← ⌘→: the visual line (D15).
        ("MoveToLeftEndOfLine", Layout(L::MoveToLineEnd { left: true, select: false })),
        ("MoveToRightEndOfLine", Layout(L::MoveToLineEnd { left: false, select: false })),
        ("MoveToLeftEndOfLineAndModifySelection", Layout(L::MoveToLineEnd { left: true, select: true })),
        ("MoveToRightEndOfLineAndModifySelection", Layout(L::MoveToLineEnd { left: false, select: true })),
        // ⌃A ⌃E: the paragraph (D15; gpui-base sends ⌃A to the visual line, `infra.md` §3.4).
        ("MoveToBeginningOfParagraph", Pure(commands::move_to_paragraph_start)),
        ("MoveToEndOfParagraph", Pure(commands::move_to_paragraph_end)),
        ("MoveToBeginningOfParagraphAndModifySelection", Pure(commands::select_to_paragraph_start)),
        ("MoveToEndOfParagraphAndModifySelection", Pure(commands::select_to_paragraph_end)),
        ("MoveToBeginningOfDocument", Pure(commands::move_to_document_start)),
        ("MoveToEndOfDocument", Pure(commands::move_to_document_end)),
        ("MoveToBeginningOfDocumentAndModifySelection", Pure(commands::select_to_document_start)),
        ("MoveToEndOfDocumentAndModifySelection", Pure(commands::select_to_document_end)),
        // Home End PgUp PgDn: scroll only (D15).
        ("ScrollToBeginningOfDocument", Layout(L::ScrollToDocumentEdge { start: true })),
        ("ScrollToEndOfDocument", Layout(L::ScrollToDocumentEdge { start: false })),
        ("ScrollPageUp", Layout(L::ScrollPage { up: true })),
        ("ScrollPageDown", Layout(L::ScrollPage { up: false })),
        ("PageUp", Layout(L::MovePage { up: true, select: false })),
        ("PageDown", Layout(L::MovePage { up: false, select: false })),
        ("PageUpAndModifySelection", Layout(L::MovePage { up: true, select: true })),
        ("PageDownAndModifySelection", Layout(L::MovePage { up: false, select: true })),
        ("CenterSelectionInVisibleArea", Layout(L::CenterSelection)),
        ("DeleteBackward", Edit(E::DeleteBackward)),
        ("DeleteBackwardByDecomposingPreviousCharacter", Pure(commands::delete_backward_by_decomposing)),
        ("DeleteForward", Pure(commands::delete_char_forward)),
        ("DeleteWordBackward", Pure(commands::delete_word_backward)),
        ("DeleteWordForward", Pure(commands::delete_word_forward)),
        // ⌘⌫ the visual line, ⌃K the paragraph (D15).
        ("DeleteToBeginningOfLine", Layout(L::DeleteToBeginningOfLine)),
        ("DeleteToEndOfParagraph", Edit(E::DeleteToEndOfParagraph)),
        ("Yank", Edit(E::Yank)),
        ("Transpose", Pure(commands::transpose)),
        ("SplitLine", Pure(commands::split_line)),
        ("InsertNewline", Pure(structure::enter)),
        ("InsertLineBreak", Pure(structure::soft_break)),
        ("InsertNewlineIgnoringFieldEditor", Pure(commands::insert_newline_ignoring_field_editor)),
        ("InsertTab", Pure(structure::indent)),
        ("InsertBacktab", Pure(structure::outdent)),
        ("InsertTabIgnoringFieldEditor", Pure(commands::insert_tab_ignoring_field_editor)),
        ("InsertSingleQuoteIgnoringSubstitution", Pure(commands::insert_single_quote_ignoring_substitution)),
        ("InsertDoubleQuoteIgnoringSubstitution", Pure(commands::insert_double_quote_ignoring_substitution)),
        ("SelectAll", Pure(commands::select_all)),
        ("Copy", Edit(E::Copy)),
        ("Cut", Edit(E::Cut)),
        ("Paste", Edit(E::Paste)),
        ("PasteAsPlainText", Edit(E::PasteAsPlainText)),
        ("Undo", Edit(E::Undo)),
        ("Redo", Edit(E::Redo)),
        ("Strong", Pure(|s| inline::toggle(s, Format::Strong))),
        ("Emphasis", Pure(|s| inline::toggle(s, Format::Emphasis))),
        ("InlineCode", Pure(|s| inline::toggle(s, Format::Code))),
        ("Strike", Pure(|s| inline::toggle(s, Format::Strike))),
        ("Hyperlink", Edit(E::Hyperlink)),
        ("Paragraph", Pure(|s| inline::set_heading(s, 0))),
        ("Heading1", Pure(|s| inline::set_heading(s, 1))),
        ("Heading2", Pure(|s| inline::set_heading(s, 2))),
        ("Heading3", Pure(|s| inline::set_heading(s, 3))),
        ("Heading4", Pure(|s| inline::set_heading(s, 4))),
        ("Heading5", Pure(|s| inline::set_heading(s, 5))),
        ("Heading6", Pure(|s| inline::set_heading(s, 6))),
        ("IncreaseHeadingLevel", Pure(|s| inline::change_heading_level(s, true))),
        ("DecreaseHeadingLevel", Pure(|s| inline::change_heading_level(s, false))),
        ("Indent", Pure(structure::indent)),
        ("Outdent", Pure(structure::outdent)),
        ("AddRowBelow", Pure(table::insert_row_below)),
        ("InsertTable", Pure(table::insert_table)),
        ("DeleteRow", Pure(table::delete_row)),
        ("MoveRowUp", Pure(|s| table::move_row(s, true))),
        ("MoveRowDown", Pure(|s| table::move_row(s, false))),
        ("MoveColumnLeft", Pure(|s| table::move_column(s, false))),
        ("MoveColumnRight", Pure(|s| table::move_column(s, true))),
        ("ResetColumnWidths", Pure(|s| table::reset_widths_at(s, s.selection().main().head()))),
        ("ToggleTaskStatus", Pure(structure::toggle_task)),
        ("SelectWord", Pure(commands::select_word)),
        ("SelectLine", Pure(commands::select_line)),
        ("JumpToSelection", Layout(L::CenterSelection)),
    ]
}

/// States the pure commands are told apart on: `‸` is the caret, `«…»` a selection.
fn fixtures() -> Vec<EditorState> {
    let docs = [
        "# Title\n\n- [ ] one two\n- thr‸ee four\n\nplain (x) text",
        "## Hea‸d\n\nbody",
        "- a\n  - b‸",
        "- [x] do‸ne\n  more",
        "a «word» here\n\n> quote",
        "| a | b |\n|---|---|\n| c‸ | d |\n| e | f |",
        "| a | b |\n|---|---|\n| c | d |\n| e | f‸ |",
        "| a‸ | b |\n|---|------|",
        "αβ\ncd‸",
        "‸start",
    ];
    docs.iter()
        .map(|marked| {
            let (mut doc, mut anchor, mut head) = (String::new(), 0, 0);
            for c in marked.chars() {
                match c {
                    '‸' => (anchor, head) = (doc.len(), doc.len()),
                    '«' => anchor = doc.len(),
                    '»' => head = doc.len(),
                    _ => doc.push(c),
                }
            }
            EditorState::with_selection(Text::from_str(&doc), Selection::single(SelRange::range(anchor, head)), Arc::new(Config::default()))
        })
        .collect()
}

/// The document and selection after `command`, or `None` when it doesn't apply.
fn outcome(state: &EditorState, command: Command) -> Option<(String, Vec<(usize, usize)>)> {
    let next = state.update(command(state)?).state();
    Some((next.doc().to_string(), next.selection().ranges().iter().map(|r| (r.anchor(), r.head())).collect()))
}

#[test]
fn actions_run_their_commands() {
    let names: HashMap<TypeId, &str> =
        key_bindings().iter().map(|b| (b.action().as_any().type_id(), name_of(b))).chain(unbound()).collect();
    let actual: HashMap<&str, Bound> = action_table().into_iter().map(|(id, bound)| (names[&id], bound)).collect();
    let wiring = wiring();
    assert_eq!(wiring.len(), actual.len(), "every action is in `wiring`");
    let states = fixtures();
    for (name, want) in wiring {
        let got = *actual.get(name).unwrap_or_else(|| panic!("no action {name}"));
        match (want, got) {
            (Pure(want), Pure(got)) => {
                let mut applies = false;
                for state in &states {
                    let expected = outcome(state, want);
                    applies |= expected.is_some();
                    assert_eq!(outcome(state, got), expected, "{name} on {:?}", state.doc().to_string());
                }
                assert!(applies, "{name}: no fixture tells it apart");
            }
            (Layout(want), Layout(got)) => assert_eq!(got, want, "{name}"),
            (Edit(want), Edit(got)) => assert_eq!(got, want, "{name}"),
            (want, got) => panic!("{name} runs {got:?}, not {want:?}"),
        }
    }
}

/// An OS update that changes the dict fails here, loudly, rather than drifting from the fixture.
#[cfg(target_os = "macos")]
#[test]
fn the_fixture_matches_the_system_dict() {
    if !std::path::Path::new(DICT_PATH).exists() {
        eprintln!("skipped: no {DICT_PATH}");
        return;
    }
    let out = std::process::Command::new("plutil").args(["-convert", "json", "-o", "-", DICT_PATH]).output().unwrap();
    assert!(out.status.success(), "plutil: {}", String::from_utf8_lossy(&out.stderr));
    let live: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let fixture: serde_json::Value = serde_json::from_str(DICT).unwrap();
    assert_eq!(live, fixture, "StandardKeyBinding.dict changed: re-decode it and review the keymap");
}
