//! pile's GPUI-free core: the pile folder, pages, saving, the edit log, and what it says about
//! when each part of a document changed.

pub mod ages;
pub mod backup;
pub mod device;
pub mod disk;
pub mod dirty;
pub mod doc;
pub mod edits;
pub mod files;
pub mod format;
mod index;
pub mod log;
pub mod page;
pub mod perf;
pub mod pile;
pub mod save;
pub mod search;
#[cfg(test)]
mod simulated;
mod sync;
pub mod time;
pub mod writer;

pub use doc::{Doc, Opened};
pub use log::{By, DocLog, Recovery, Src};
pub use page::Page;
pub use pile::PileDir;
