//! pile-editor: a Typora-model Markdown editor element for GPUI (docs/PLAN-editor.md, E3). The document, its
//! parse and every edit live in `pile-markdown`; this crate lays out, paints and takes input.
//!
//! The host makes a [`MarkdownEditor`] entity, binds [`keymap::key_bindings`] (rebinding what it likes), and
//! renders the entity; it listens to [`EditorEvent`]s.

pub mod atom;
pub mod conceal;
pub mod editor;
pub mod element;
pub mod figure;
pub mod find;
mod fold;
pub mod heights;
pub mod highlight;
pub mod image;
pub mod keymap;
pub mod layout;
pub mod math;
mod modes;
pub mod style;
pub mod viewport;
pub mod touch;
pub mod viewer;
#[cfg(all(test, target_os = "macos"))]
mod tests;

pub use editor::{EditorEvent, HostMark, MarkdownEditor, ViewConfig};
pub use element::EditorElement;
pub use find::{Direction, FindStatus, FoundMatch, MATCH_CAP, NotMade, PageSearch, Painted};
pub use highlight::{CodeClass, CodeSpans, Highlighter, code_colours};
pub use figure::{ImagePlacement, PageImage};
pub use image::{ImageInfo, ImageSize, ImageSource, Images, Length};
pub use math::{Formula, Formulas, MathRequest, MathShown, MathSlot};
pub use layout::DisplayTransform;
pub use style::{Blink, CaretShape, CaretStyle, EditorStyle, MIN_MARKER_CONTRAST, composite, contrast_ratio};
pub use touch::{SelectionEdge, TouchMenu, TouchMenuItem, TouchSelectionSnapshot};
pub use viewer::{ImageViewer, ViewerEvent, Zoom};
pub use viewport::{Autoscroll, ScrollAnchor};

/// Property-test cases: `PROPTEST_CASES` when set, else `default` (as pile-markdown's).
#[cfg(test)]
pub(crate) fn proptest_config(default: u32) -> proptest::prelude::ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    proptest::prelude::ProptestConfig::with_cases(cases)
}
