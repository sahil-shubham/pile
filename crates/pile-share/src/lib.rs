//! A note as a public web page (`docs/research/sharing.md`): rendered on the device to one static HTML page in
//! pile's look (no JavaScript, light and dark, phone-width), the images it shows re-encoded beside it, and the
//! files that make a share under `p/<id>/`, published through a [`Publisher`]: a folder now, pile's own server
//! when it has one. No GPUI and no knowledge of the pile's folder: the app resolves what a note links to and
//! which images it shows ([`Resolve`]).

pub mod id;
pub mod images;
pub mod page;
pub mod publish;
pub mod render;

pub use id::ShareId;
pub use page::{Page, PageOptions, Palette, render as render_page};
pub use publish::{Bundle, FolderPublisher, Manifest, Publisher, publish, shares};
pub use render::{ImageRef, NoteLink, Resolve, Scan, SharedImage, scan, slug};
