//! The document side of pile-editor, a Typora-model Markdown editor: the file's bytes, the changes made to
//! them, the selection, transactions and undo history. No GPUI (docs/PLAN-editor.md, I8).
//!
//! The document is the file's bytes and changes only through a [`ChangeSet`] (I1); state changes only
//! through a [`Transaction`] (I2); positions are UTF-8 byte offsets on char boundaries (I3).

pub mod change;
pub mod history;
pub mod selection;
pub mod state;
pub mod text;
pub mod transaction;

pub use change::{Assoc, Change, ChangeDesc, ChangeSet, Edit, Touch, Track};
pub use history::{Grouping, HistoryConfig, JoinFn, redo, redo_selection, undo, undo_selection};
pub use selection::{Px, SelRange, Selection};
pub use state::{Clock, Config, EditorState, ManualClock, RangeChange, SystemClock};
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
