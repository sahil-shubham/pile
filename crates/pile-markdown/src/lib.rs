//! The document side of pile-editor, a Typora-model Markdown editor: the file's bytes, the changes made to
//! them, the selection, transactions and undo history. No GPUI (docs/PLAN-editor.md, I8).
//!
//! The document is the file's bytes and changes only through a [`ChangeSet`] (I1); state changes only
//! through a [`Transaction`] (I2); positions are UTF-8 byte offsets on char boundaries (I3).

// The vendored pulldown-cmark (src/pulldown/VENDOR.md) names `alloc::` paths, as upstream does.
extern crate alloc;

pub mod change;
pub mod colour;
pub mod commands;
pub mod decoration;
pub mod events;
pub mod focus;
#[cfg(feature = "fuzz")]
#[doc(hidden)]
pub mod fuzz;
pub mod history;
pub mod rangeset;
pub mod reveal;
pub mod search;
pub mod selection;
pub mod state;
pub mod syntax;
pub mod text;
// Vendored pulldown-cmark: private, so pile owns the parser source (docs/PLAN-editor.md, D23). Its public API
// is wider than pile uses; unused parts of it are not pile's dead code.
#[allow(dead_code, unused_imports)]
mod pulldown;
pub mod transaction;

pub use change::{Assoc, Change, ChangeDesc, ChangeSet, Edit, Touch, Track};
pub use colour::Colour;
pub use decoration::{LineBreaks, ViewMode};
pub use history::{Grouping, HistoryConfig, JoinFn, redo, redo_selection, undo, undo_selection};
pub use selection::{Px, SelRange, Selection};
pub use state::{Clock, Config, EditorState, EnterMode, ManualClock, OwnFrontmatter, Provisional, RangeChange, SystemClock};
pub use text::{Line, Text};
pub use transaction::{
    ChangeFilter, ChangeVerdict, Changes, Delete, Effect, HistoryPolicy, HostEffect, Input, InvertEffects, Isolate,
    Origin, Select, Transaction, TransactionFilter, TransactionSpec, UserEvent,
};

/// Property-test cases: `PROPTEST_CASES` when set (the E0 gate runs 10,000), else `default`.
#[cfg(test)]
pub(crate) fn proptest_config(default: u32) -> proptest::prelude::ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    proptest::prelude::ProptestConfig::with_cases(cases)
}

/// The full parse a state's syntax must equal (I9): its document, its provisional line read as typed (I4′).
#[cfg(test)]
pub(crate) fn full_parse(state: &EditorState) -> syntax::Syntax {
    syntax::Syntax::parse_provisional(state.doc(), state.provisional().map(|p| p.line))
}

/// A syntax as the oracle compares it: every block but its id, and the line read as typed.
#[cfg(test)]
pub(crate) fn syntax_shape(syntax: &syntax::Syntax) -> (Vec<(usize, usize, syntax::BlockData)>, Option<usize>) {
    (syntax.blocks().map(|(start, b)| (start, b.len(), b.data().clone())).collect(), syntax.provisional())
}
