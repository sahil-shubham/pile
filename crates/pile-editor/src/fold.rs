//! D26 in the view: the host's own frontmatter, folded while no selection end is inside it. The state decides
//! (`EditorState::fold`); the view follows it here, except that a fold waits for the pointer's freeze and a
//! composition to end, so a click in the page doesn't move the line under the pointer mid-click.

use gpui::Context;
use pile_markdown::commands;

use crate::editor::MarkdownEditor;

impl MarkdownEditor {
    /// Follows the state's fold into the layout and heights: block 0 collapses or opens, its height re-estimated
    /// at once so no frame shows the other state's height (Obsidian's flicker between notes). Opening is
    /// immediate; folding waits while the pointer is frozen or text is being composed.
    pub(crate) fn sync_fold(&mut self) {
        let fold = self.state().fold().map(|fold| fold.end);
        let held = self.pointer_frozen || self.marked_range().is_some();
        if fold == self.view.oracle.fold || (self.view.oracle.fold.is_none() && held) {
            return;
        }
        self.view.oracle.fold = fold;
        let state = self.state().clone();
        self.view.heights.refold(state.syntax(), state.doc(), &self.view.oracle);
        self.view.laid.clear();
    }

    /// Folds the host's open frontmatter: the caret goes to the page's start. Pile binds it to Esc, which
    /// pile-editor's keymap leaves to the host. Returns whether anything happened.
    pub fn close_frontmatter(&mut self, cx: &mut Context<Self>) -> bool {
        let spec = commands::close_frontmatter(self.state());
        self.dispatch(spec, cx)
    }

    /// Opens the host's folded frontmatter, as ↑ from the page's first row does: the caret goes to the end of its
    /// last property line. For a host with a caret of its own (Vim's `k`, [`MarkdownEditor::row_step`]). Returns
    /// whether anything happened.
    pub fn open_frontmatter(&mut self, cx: &mut Context<Self>) -> bool {
        let spec = commands::open_frontmatter(self.state());
        self.dispatch(spec, cx)
    }

    /// Whether the view shows the host's frontmatter folded.
    pub fn frontmatter_folded(&self) -> bool {
        self.view.oracle.fold.is_some()
    }
}
