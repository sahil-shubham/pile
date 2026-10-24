//! pile-editor: a Typora-model Markdown editor element for GPUI (docs/PLAN-editor.md, E3). The document, its
//! parse and every edit live in `pile-markdown`; this crate lays out, paints and takes input.
//!
//! The host makes a [`MarkdownEditor`] entity, binds [`keymap::key_bindings`] (rebinding what it likes), and
//! renders the entity; it listens to [`EditorEvent`]s.

pub mod conceal;
pub mod editor;
pub mod element;
mod fold;
pub mod heights;
pub mod keymap;
pub mod layout;
pub mod style;
pub mod viewport;
pub mod touch;
#[cfg(all(test, target_os = "macos"))]
mod tests;

pub use editor::{EditorEvent, HostMark, MarkdownEditor, ViewConfig};
pub use element::EditorElement;
pub use layout::DisplayTransform;
pub use style::{Blink, CaretShape, CaretStyle, EditorStyle};
pub use touch::{SelectionEdge, TouchMenu, TouchMenuItem, TouchSelectionSnapshot};
pub use viewport::{Autoscroll, ScrollAnchor};

/// Property-test cases: `PROPTEST_CASES` when set, else `default` (as pile-markdown's).
#[cfg(test)]
pub(crate) fn proptest_config(default: u32) -> proptest::prelude::ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    proptest::prelude::ProptestConfig::with_cases(cases)
}
