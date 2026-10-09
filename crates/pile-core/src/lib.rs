//! pile's GPUI-free core: the pile folder, pages, saving, and the edit log.

pub mod doc;
pub mod files;
pub mod log;
pub mod page;
pub mod perf;
pub mod pile;
pub mod save;
pub mod time;
pub mod writer;

pub use doc::{Doc, Opened};
pub use log::{By, DocLog, Recovery, Src};
pub use page::Page;
pub use pile::PileDir;
