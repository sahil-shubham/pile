//! Highlighting from the window: Edit → Highlight and the right-click menu put the selection, or
//! the highlight the caret is in, in a colour, or take the highlight away (`crate::highlight`).

use gpui_kit::{Context, Window};

use super::Pad;
use crate::highlight::{self, Colour};
use crate::markdown::{self, Role};

impl Pad {
    /// Highlights in `colour`, or takes the highlight away (`None`): one edit, which ⌘Z takes
    /// back. Code, frontmatter and links' addresses are never highlighted or read as highlights.
    pub(super) fn highlight(
        &mut self,
        colour: Option<Colour>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A page with no writer is read-only here (too large, or it couldn't be opened).
        if self.writer.is_none() {
            return;
        }
        let (text, selection) = {
            let editor = self.editor.read(cx);
            (editor.value().to_string(), editor.selected_range())
        };
        let roles = markdown::marks(&text);
        let quiet = |i: usize| {
            let r = roles[i];
            r.has(Role::Code) || r.has(Role::CodeBlock) || r.has(Role::Meta) || r.has(Role::Url)
        };
        if let Some(edit) = highlight::apply(&text, selection, colour, quiet) {
            self.edit(edit.range, &edit.with, edit.select, window, cx);
        }
    }
}
