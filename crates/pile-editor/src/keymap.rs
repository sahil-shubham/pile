//! The editor's own macOS keymap (D15). GPUI drops the selector AppKit resolves for a key and re-dispatches the
//! keystroke, and ⌃ chords never reach AppKit's text system (`e3/interaction.md` §5.1), so every Mac text key is
//! a GPUI binding here: AppKit's `StandardKeyBinding.dict` (decoded in `keymap/StandardKeyBinding.json`), the
//! `NSResponder` menu keys (⌘A ⌘Z ⇧⌘Z ⌘X ⌘C ⌘V ⇧⌘V) and Typora's Markdown keys (`research/typora/style.md` §8).
//!
//! Actions are named after the AppKit selector (`moveWordLeft:` → [`MoveWordLeft`]) or Typora's menu item
//! (Strong → [`Strong`]), and all live in the [`CONTEXT`] key context, so a host binds over any of them in a more
//! specific context. [`action_table`] says what each action does: a pure pile-markdown command, a command that
//! needs the layout, or one that needs the editor (clipboard, kill ring, history, auto-pair settings).
//!
//! Rules (D15, `infra.md` §3.2):
//! - Printable keys are never bound, so GPUI's "IME first" path for them keeps working.
//! - ⌘← ⌘→ ⌘⌫ act on the visual line (layout); ⌃A ⌃E ⌃K on the paragraph (pure, ⌃K through the kill ring).
//! - Home, End, PgUp and PgDn without modifiers scroll and leave the caret.
//!
//! Left out on purpose (the table test checks each is unbound):
//! - Dict entries for the host or the system: ⌃⇥ ⌃⇧⇥ (key-view loop), Esc ⌘. (`cancelOperation:`), F5 ⌥Esc
//!   (`complete:`), ⌘Space ⌥⌘Space ⌃⌘Space (input sources), and Clear (`delete:`), which GPUI has no key name for.
//! - Writing direction (`makeTextWritingDirection…:` ⌃⌥⌘←→↓, `insertRightToLeftSlash:` ⌃/): bidi is E8 (D19),
//!   and Markdown has nowhere to store a direction (D24). The `makeBaseWritingDirection…:` keys ⌃⌘←→↓ are
//!   Typora's table moves instead, as in Typora, where a menu key equivalent wins over the dict.
//! - Typora keys with no rule written down to build from (`e2/structure.md`, `research/typora`): ⌘\ Clear
//!   Format, ⌘E Select Styled Scope, ⌥⌘P Select Block, the Delete forms ⇧⌘D ⌥⇧⌘L ⌥⇧⌘E ⌥⇧⌘P,
//!   ⌥⌘C ⌥⌘Q ⌥⌘O ⌥⌘U ⌥⌘X block conversions, ⌥⌘- Horizontal Line, ⌃⌘I Insert Image, ⌥⌘L ⌥⌘R link reference and
//!   footnote, ⌃- Comment. ⌘U Underline has no CommonMark form (D24) and ⌥⌘B Math Block is out of scope.
//!   ⇧⌘H (highlight) needs a colour, which is pile's choice: the host binds [`pile_markdown::commands::inline::highlight`].

use std::any::TypeId;

use gpui::{Action, KeyBinding};
use pile_markdown::commands::inline::{self, Format};
use pile_markdown::commands::{self, Command, structure, table};

/// The key context the editor sets on its focused element.
pub const CONTEXT: &str = "MarkdownEditor";

/// What an action does.
#[derive(Clone, Copy, Debug)]
pub enum Bound {
    /// A pile-markdown command: the editor dispatches what it returns, or lets the key through on `None`.
    Pure(Command),
    /// Needs the laid-out lines or the viewport (D14).
    Layout(LayoutCommand),
    /// Needs editor state beyond the document: the clipboard, the kill ring, the history or auto-pair settings.
    Edit(EditCommand),
}

/// Commands over the layout (`pile_markdown::commands::layout`, D14). `select` extends the selection's head
/// instead of moving a caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutCommand {
    /// ↑ ↓ ⌃P ⌃N (`moveUp:`, `moveDown:`): one visual line by CM6's y-scan at the goal x.
    MoveVertically { up: bool, select: bool },
    /// ⌘← ⌘→ ⌃← ⌃→ (`moveToLeftEndOfLine:`, `moveToRightEndOfLine:`): the visual line's left or right end.
    MoveToLineEnd { left: bool, select: bool },
    /// ⌘⌫ (`deleteToBeginningOfLine:`): back to the visual line's start, or the line break when already there.
    DeleteToBeginningOfLine,
    /// ⌥PgUp ⌥PgDn ⌃V, ⇧PgUp ⇧PgDn ⌃⇧V (`pageUp:`, `pageDown:`): the caret a page up or down, the view with it.
    MovePage { up: bool, select: bool },
    /// PgUp PgDn ⌃↑ ⌃↓ (`scrollPageUp:`, `scrollPageDown:`): a page of scroll; the caret stays.
    ScrollPage { up: bool },
    /// Home End (`scrollToBeginningOfDocument:`, `scrollToEndOfDocument:`): scroll to an end; the caret stays.
    ScrollToDocumentEdge { start: bool },
    /// ⌃L (`centerSelectionInVisibleArea:`) and Typora's ⌘J (Jump to Selection): scroll the main selection's head
    /// to the middle (`Autoscroll::Center`). Typora's ⌘J was not observed; it takes ⌃L's scroll.
    CenterSelection,
}

/// Commands the editor implements with state of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    /// ⌫ ⌃H: `inline::backspace_pair` with the editor's auto-pair setting, then `structure::backspace`.
    DeleteBackward,
    /// ⌃K: `KillRing::kill`, into the editor's kill ring, not the clipboard (`infra.md` §3.2).
    DeleteToEndOfParagraph,
    /// ⌃Y: `KillRing::yank`.
    Yank,
    /// ⌘K (Typora's Hyperlink): `inline::link` with the clipboard's text.
    Hyperlink,
    Copy,
    Cut,
    /// ⌘V: `inline::paste` with the clipboard's text.
    Paste,
    /// ⇧⌘V: `inline::paste(…, plain = true)`.
    PasteAsPlainText,
    /// ⌘Z: `history::undo`.
    Undo,
    /// ⇧⌘Z: `history::redo`.
    Redo,
}

/// Declares the actions and [`action_table`] together, so every action has exactly one entry.
macro_rules! editor_actions {
    ($($(#[$doc:meta])* $name:ident => $bound:expr,)*) => {
        gpui::actions!(markdown_editor, [$($(#[$doc])* $name),*]);

        /// What each action does, by its type: the editor registers each with `window.on_action`.
        pub fn action_table() -> Vec<(TypeId, Bound)> {
            vec![$((TypeId::of::<$name>(), $bound)),*]
        }
    };
}

use Bound::{Edit, Layout, Pure};
use LayoutCommand::*;

editor_actions! {
    // --- AppKit's StandardKeyBinding.dict. ---
    /// ← (`moveLeft:`). Logical, which is visual in left-to-right text; visual order in bidi text is E8 (D19).
    MoveLeft => Pure(commands::move_char_backward),
    /// → (`moveRight:`).
    MoveRight => Pure(commands::move_char_forward),
    MoveLeftAndModifySelection => Pure(commands::select_char_backward),
    MoveRightAndModifySelection => Pure(commands::select_char_forward),
    MoveBackward => Pure(commands::move_char_backward),
    MoveForward => Pure(commands::move_char_forward),
    MoveBackwardAndModifySelection => Pure(commands::select_char_backward),
    MoveForwardAndModifySelection => Pure(commands::select_char_forward),
    MoveUp => Layout(MoveVertically { up: true, select: false }),
    MoveDown => Layout(MoveVertically { up: false, select: false }),
    MoveUpAndModifySelection => Layout(MoveVertically { up: true, select: true }),
    MoveDownAndModifySelection => Layout(MoveVertically { up: false, select: true }),
    MoveWordLeft => Pure(commands::move_word_backward),
    MoveWordRight => Pure(commands::move_word_forward),
    MoveWordLeftAndModifySelection => Pure(commands::select_word_backward),
    MoveWordRightAndModifySelection => Pure(commands::select_word_forward),
    MoveWordBackward => Pure(commands::move_word_backward),
    MoveWordForward => Pure(commands::move_word_forward),
    MoveWordBackwardAndModifySelection => Pure(commands::select_word_backward),
    MoveWordForwardAndModifySelection => Pure(commands::select_word_forward),
    /// ⌥↑ (`[moveBackward:, moveToBeginningOfParagraph:]`). In a table it is Typora's Move Row Up (D17), first.
    MoveParagraphBackward => Pure(|s| table::move_row(s, true).or_else(|| commands::move_paragraph_backward(s))),
    /// ⌥↓ (`[moveForward:, moveToEndOfParagraph:]`); in a table, Move Row Down.
    MoveParagraphForward => Pure(|s| table::move_row(s, false).or_else(|| commands::move_paragraph_forward(s))),
    MoveParagraphBackwardAndModifySelection => Pure(commands::select_paragraph_backward),
    MoveParagraphForwardAndModifySelection => Pure(commands::select_paragraph_forward),
    MoveToLeftEndOfLine => Layout(MoveToLineEnd { left: true, select: false }),
    MoveToRightEndOfLine => Layout(MoveToLineEnd { left: false, select: false }),
    MoveToLeftEndOfLineAndModifySelection => Layout(MoveToLineEnd { left: true, select: true }),
    MoveToRightEndOfLineAndModifySelection => Layout(MoveToLineEnd { left: false, select: true }),
    MoveToBeginningOfParagraph => Pure(commands::move_to_paragraph_start),
    MoveToEndOfParagraph => Pure(commands::move_to_paragraph_end),
    MoveToBeginningOfParagraphAndModifySelection => Pure(commands::select_to_paragraph_start),
    MoveToEndOfParagraphAndModifySelection => Pure(commands::select_to_paragraph_end),
    MoveToBeginningOfDocument => Pure(commands::move_to_document_start),
    MoveToEndOfDocument => Pure(commands::move_to_document_end),
    MoveToBeginningOfDocumentAndModifySelection => Pure(commands::select_to_document_start),
    MoveToEndOfDocumentAndModifySelection => Pure(commands::select_to_document_end),
    ScrollToBeginningOfDocument => Layout(ScrollToDocumentEdge { start: true }),
    ScrollToEndOfDocument => Layout(ScrollToDocumentEdge { start: false }),
    ScrollPageUp => Layout(ScrollPage { up: true }),
    ScrollPageDown => Layout(ScrollPage { up: false }),
    PageUp => Layout(MovePage { up: true, select: false }),
    PageDown => Layout(MovePage { up: false, select: false }),
    PageUpAndModifySelection => Layout(MovePage { up: true, select: true }),
    PageDownAndModifySelection => Layout(MovePage { up: false, select: true }),
    CenterSelectionInVisibleArea => Layout(CenterSelection),
    DeleteBackward => Edit(EditCommand::DeleteBackward),
    DeleteBackwardByDecomposingPreviousCharacter => Pure(commands::delete_backward_by_decomposing),
    DeleteForward => Pure(commands::delete_char_forward),
    DeleteWordBackward => Pure(commands::delete_word_backward),
    DeleteWordForward => Pure(commands::delete_word_forward),
    DeleteToBeginningOfLine => Layout(LayoutCommand::DeleteToBeginningOfLine),
    DeleteToEndOfParagraph => Edit(EditCommand::DeleteToEndOfParagraph),
    Yank => Edit(EditCommand::Yank),
    Transpose => Pure(commands::transpose),
    /// ⌃O (`[insertNewlineIgnoringFieldEditor:, moveBackward:]`): a line break, the caret before it.
    SplitLine => Pure(commands::split_line),
    /// ↩: Typora's Enter (D16), a table's first (D17).
    InsertNewline => Pure(structure::enter),
    /// ⌃↩, and Typora's ⇧↩: a soft line break.
    InsertLineBreak => Pure(structure::soft_break),
    InsertNewlineIgnoringFieldEditor => Pure(commands::insert_newline_ignoring_field_editor),
    /// ⇥: the next table cell, else nest a list item, else a tab.
    InsertTab => Pure(structure::indent),
    /// ⇧⇥: the previous table cell, else outdent.
    InsertBacktab => Pure(structure::outdent),
    InsertTabIgnoringFieldEditor => Pure(commands::insert_tab_ignoring_field_editor),
    InsertSingleQuoteIgnoringSubstitution => Pure(commands::insert_single_quote_ignoring_substitution),
    InsertDoubleQuoteIgnoringSubstitution => Pure(commands::insert_double_quote_ignoring_substitution),

    // --- NSResponder's menu keys. ---
    SelectAll => Pure(commands::select_all),
    Copy => Edit(EditCommand::Copy),
    Cut => Edit(EditCommand::Cut),
    Paste => Edit(EditCommand::Paste),
    PasteAsPlainText => Edit(EditCommand::PasteAsPlainText),
    Undo => Edit(EditCommand::Undo),
    Redo => Edit(EditCommand::Redo),

    // --- Typora's Markdown keys. ---
    Strong => Pure(|s| inline::toggle(s, Format::Strong)),
    Emphasis => Pure(|s| inline::toggle(s, Format::Emphasis)),
    InlineCode => Pure(|s| inline::toggle(s, Format::Code)),
    Strike => Pure(|s| inline::toggle(s, Format::Strike)),
    Hyperlink => Edit(EditCommand::Hyperlink),
    Paragraph => Pure(|s| inline::set_heading(s, 0)),
    Heading1 => Pure(|s| inline::set_heading(s, 1)),
    Heading2 => Pure(|s| inline::set_heading(s, 2)),
    Heading3 => Pure(|s| inline::set_heading(s, 3)),
    Heading4 => Pure(|s| inline::set_heading(s, 4)),
    Heading5 => Pure(|s| inline::set_heading(s, 5)),
    Heading6 => Pure(|s| inline::set_heading(s, 6)),
    IncreaseHeadingLevel => Pure(|s| inline::change_heading_level(s, true)),
    DecreaseHeadingLevel => Pure(|s| inline::change_heading_level(s, false)),
    Indent => Pure(structure::indent),
    Outdent => Pure(structure::outdent),
    AddRowBelow => Pure(table::insert_row_below),
    /// ⌥⌘T: Typora's Insert Table with its dialog's default, 3 columns × 4 rows (D17).
    InsertTable => Pure(table::insert_table),
    DeleteRow => Pure(table::delete_row),
    MoveRowUp => Pure(|s| table::move_row(s, true)),
    MoveRowDown => Pure(|s| table::move_row(s, false)),
    MoveColumnLeft => Pure(|s| table::move_column(s, false)),
    MoveColumnRight => Pure(|s| table::move_column(s, true)),
    /// Reset Column Widths (D17), the right-click menu's: the caret's table back to equal runs. No key: the host's
    /// menu dispatches it.
    ResetColumnWidths => Pure(|s| table::reset_widths_at(s, s.selection().main().head())),
    ToggleTaskStatus => Pure(structure::toggle_task),
    SelectWord => Pure(commands::select_word),
    /// ⌘L (Select Line/Sentence): the hard line.
    SelectLine => Pure(commands::select_line),
    JumpToSelection => Layout(CenterSelection),
}

fn bind<A: Action>(keystrokes: &str, action: A) -> KeyBinding {
    KeyBinding::new(keystrokes, action, Some(CONTEXT))
}

/// The default bindings, all in [`CONTEXT`]. Key names are GPUI's for macOS: ⇧ with a symbol key arrives as the
/// shifted symbol (`ctrl-"` for ⌃⇧', `ctrl-~` for ⌃⇧`), and keypad Enter as `enter`.
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        // StandardKeyBinding.dict.
        bind("left", MoveLeft),
        bind("right", MoveRight),
        bind("shift-left", MoveLeftAndModifySelection),
        bind("shift-right", MoveRightAndModifySelection),
        bind("ctrl-b", MoveBackward),
        bind("ctrl-f", MoveForward),
        bind("ctrl-shift-b", MoveBackwardAndModifySelection),
        bind("ctrl-shift-f", MoveForwardAndModifySelection),
        bind("up", MoveUp),
        bind("ctrl-p", MoveUp),
        bind("down", MoveDown),
        bind("ctrl-n", MoveDown),
        bind("shift-up", MoveUpAndModifySelection),
        bind("ctrl-shift-p", MoveUpAndModifySelection),
        bind("shift-down", MoveDownAndModifySelection),
        bind("ctrl-shift-n", MoveDownAndModifySelection),
        bind("alt-left", MoveWordLeft),
        bind("alt-right", MoveWordRight),
        bind("alt-shift-left", MoveWordLeftAndModifySelection),
        bind("alt-shift-right", MoveWordRightAndModifySelection),
        bind("ctrl-alt-b", MoveWordBackward),
        bind("ctrl-alt-f", MoveWordForward),
        bind("ctrl-alt-shift-b", MoveWordBackwardAndModifySelection),
        bind("ctrl-alt-shift-f", MoveWordForwardAndModifySelection),
        bind("alt-up", MoveParagraphBackward),
        bind("alt-down", MoveParagraphForward),
        bind("alt-shift-up", MoveParagraphBackwardAndModifySelection),
        bind("alt-shift-down", MoveParagraphForwardAndModifySelection),
        bind("cmd-left", MoveToLeftEndOfLine),
        bind("ctrl-left", MoveToLeftEndOfLine),
        bind("cmd-right", MoveToRightEndOfLine),
        bind("ctrl-right", MoveToRightEndOfLine),
        bind("cmd-shift-left", MoveToLeftEndOfLineAndModifySelection),
        bind("ctrl-shift-left", MoveToLeftEndOfLineAndModifySelection),
        bind("cmd-shift-right", MoveToRightEndOfLineAndModifySelection),
        bind("ctrl-shift-right", MoveToRightEndOfLineAndModifySelection),
        bind("ctrl-a", MoveToBeginningOfParagraph),
        bind("ctrl-e", MoveToEndOfParagraph),
        bind("ctrl-shift-a", MoveToBeginningOfParagraphAndModifySelection),
        bind("ctrl-shift-e", MoveToEndOfParagraphAndModifySelection),
        bind("cmd-up", MoveToBeginningOfDocument),
        bind("cmd-down", MoveToEndOfDocument),
        bind("cmd-shift-up", MoveToBeginningOfDocumentAndModifySelection),
        bind("shift-home", MoveToBeginningOfDocumentAndModifySelection),
        bind("cmd-shift-down", MoveToEndOfDocumentAndModifySelection),
        bind("shift-end", MoveToEndOfDocumentAndModifySelection),
        bind("home", ScrollToBeginningOfDocument),
        bind("end", ScrollToEndOfDocument),
        bind("pageup", ScrollPageUp),
        bind("ctrl-up", ScrollPageUp),
        bind("pagedown", ScrollPageDown),
        bind("ctrl-down", ScrollPageDown),
        bind("alt-pageup", PageUp),
        bind("alt-pagedown", PageDown),
        bind("ctrl-v", PageDown),
        bind("shift-pageup", PageUpAndModifySelection),
        bind("shift-pagedown", PageDownAndModifySelection),
        bind("ctrl-shift-v", PageDownAndModifySelection),
        bind("ctrl-l", CenterSelectionInVisibleArea),
        bind("backspace", DeleteBackward),
        bind("ctrl-h", DeleteBackward),
        bind("ctrl-backspace", DeleteBackwardByDecomposingPreviousCharacter),
        bind("delete", DeleteForward),
        bind("ctrl-d", DeleteForward),
        bind("alt-backspace", DeleteWordBackward),
        bind("ctrl-alt-backspace", DeleteWordBackward),
        bind("ctrl-alt-h", DeleteWordBackward),
        bind("alt-delete", DeleteWordForward),
        bind("cmd-backspace", DeleteToBeginningOfLine),
        bind("ctrl-k", DeleteToEndOfParagraph),
        bind("ctrl-y", Yank),
        bind("ctrl-t", Transpose),
        bind("ctrl-o", SplitLine),
        bind("enter", InsertNewline),
        bind("ctrl-enter", InsertLineBreak),
        bind("alt-enter", InsertNewlineIgnoringFieldEditor),
        bind("tab", InsertTab),
        bind("shift-tab", InsertBacktab),
        bind("alt-tab", InsertTabIgnoringFieldEditor),
        bind("ctrl-'", InsertSingleQuoteIgnoringSubstitution),
        bind("ctrl-\"", InsertDoubleQuoteIgnoringSubstitution),
        // NSResponder's menu keys.
        bind("cmd-a", SelectAll),
        bind("cmd-c", Copy),
        bind("cmd-x", Cut),
        bind("cmd-v", Paste),
        bind("cmd-shift-v", PasteAsPlainText),
        bind("cmd-z", Undo),
        bind("cmd-shift-z", Redo),
        // Typora (`research/typora/style.md` §8).
        bind("cmd-b", Strong),
        bind("cmd-i", Emphasis),
        bind("ctrl-`", InlineCode),
        bind("ctrl-~", Strike),
        bind("cmd-k", Hyperlink),
        bind("cmd-0", Paragraph),
        bind("cmd-1", Heading1),
        bind("cmd-2", Heading2),
        bind("cmd-3", Heading3),
        bind("cmd-4", Heading4),
        bind("cmd-5", Heading5),
        bind("cmd-6", Heading6),
        bind("cmd-=", IncreaseHeadingLevel),
        bind("cmd--", DecreaseHeadingLevel),
        bind("cmd-]", Indent),
        bind("cmd-[", Outdent),
        bind("cmd-enter", AddRowBelow),
        bind("cmd-shift-backspace", DeleteRow),
        bind("ctrl-cmd-up", MoveRowUp),
        bind("ctrl-cmd-down", MoveRowDown),
        bind("alt-cmd-t", InsertTable),
        bind("ctrl-cmd-left", MoveColumnLeft),
        bind("ctrl-cmd-right", MoveColumnRight),
        bind("ctrl-x", ToggleTaskStatus),
        bind("cmd-d", SelectWord),
        bind("cmd-l", SelectLine),
        bind("cmd-j", JumpToSelection),
        bind("shift-enter", InsertLineBreak),
    ]
}

#[cfg(test)]
mod tests;
