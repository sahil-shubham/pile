//! Sharing a note as a public web page (`docs/research/sharing.md`): Share (⌘⇧S, the title bar, File → Share…) opens its popover
//! (`share_sheet`), which renders the note with `pile_share` and publishes it; Settings lists what's shared.
//!
//! - **What's shared**: the note as it is on screen, rendered on this device; the notes it links to only when
//!   ticked in the sheet (each its own page); the images it shows. A link to a note that isn't shared is plain
//!   text. Day pages (anything in `days/`) are never offered: they're the journal.
//! - **Where**: pile's own server when the pile syncs through one (`<server>/p/<id>/`), else a folder in the pile
//!   (`.pile/shares/`, the same layout, for any static host). Either is a [`Publisher`].
//! - **What this device remembers** (`.pile/shares.json`, never synced and never published): which note each
//!   share is, so sharing it again updates the same page and Settings can name it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ClipboardItem, Global, Hsla, SharedString, Window, div, px};
use pile_core::PileDir;
use pile_editor::Highlighter;
use pile_share::publish::{self, Publisher};
use pile_share::{
    Bundle, FolderPublisher, ImageRef, NoteLink, PageOptions, Resolve, ShareId, SharedImage,
};
use serde::{Deserialize, Serialize};

use crate::style::Style;

/// What this device remembers of its shares, in `.pile/`.
pub const REGISTRY: &str = "shares.json";

/// Said wherever sharing starts: what a share is, plainly.
pub const PUBLIC_LINE: &str = "Anyone with the link can read it.";

/// Said on a day page's popover instead: what's being shared is the whole day.
pub const DAY_PUBLIC_LINE: &str = "Anyone with the link can read this whole day.";

// ---- What this device remembers -------------------------------------------------------------------------------

/// A note this device shared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The note, relative to the pile, with `/`.
    pub note: String,
    pub id: ShareId,
    pub title: String,
    /// The page's address.
    pub url: String,
    /// Where it's published ([`Place::name`]).
    pub place: String,
    /// Whether search engines may list it.
    #[serde(default)]
    pub index: bool,
    /// When it was last shared, Unix seconds.
    pub updated: i64,
}

/// `.pile/shares.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default)]
    pub shares: Vec<Entry>,
}

impl Registry {
    pub fn load(pile: &PileDir) -> Registry {
        std::fs::read(pile.private().join(REGISTRY))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, pile: &PileDir) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        pile_core::save::write_atomic(&pile.private().join(REGISTRY), &bytes).map(|_| ())
    }

    /// The share of `note` (relative, with `/`) at `place`.
    pub fn of(&self, note: &str, place: &str) -> Option<&Entry> {
        self.shares
            .iter()
            .find(|e| e.note == note && e.place == place)
    }

    fn put(&mut self, entry: Entry) {
        self.shares
            .retain(|e| !(e.note == entry.note && e.place == entry.place) && e.id != entry.id);
        self.shares.push(entry);
    }
}

// ---- Where shares go ------------------------------------------------------------------------------------------

/// Where shares are published.
#[derive(Clone)]
pub struct Place {
    pub publisher: Arc<dyn Publisher>,
    /// `folder`, or the server's address.
    pub name: String,
    /// How the sheet names it to people.
    pub label: String,
}

/// The folder shares go to while the pile has no server.
pub fn folder(pile: &PileDir) -> PathBuf {
    pile.private().join("shares")
}

/// Where this pile's shares go: its server when it syncs through one, else the folder.
pub fn place(pile: &PileDir, connection: Option<&pile_sync::connection::Connection>) -> Place {
    if let Some(server) = connection.and_then(|c| c.server.as_ref())
        && let Ok(store) = server.store()
    {
        return Place {
            publisher: Arc::new(ServerPublisher(store)),
            name: server.url.clone(),
            label: format!("your server, {}", host(&server.url)),
        };
    }
    Place {
        publisher: Arc::new(FolderPublisher::new(folder(pile))),
        name: "folder".into(),
        label: "a folder on this device (.pile/shares), until the pile has a server".into(),
    }
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

/// pile's own server, holding shares under `p/` and serving them at `<server>/p/<id>/` (the routes are the
/// server's, `crates/pile-server`).
struct ServerPublisher(pile_sync::server::ServerStore);

impl Publisher for ServerPublisher {
    fn page_url(&self, id: &ShareId) -> String {
        self.0.public_url(&id.to_string())
    }

    fn put(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        // The page, the manifest and the marker are written over; an image already there (`false`) is named by
        // its content, so it holds these bytes.
        self.0.share_put(name, bytes).map(|_| ())
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        pile_sync::store::Store::get(&self.0, name)
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        pile_sync::store::Store::list(&self.0, prefix)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        pile_sync::store::Store::delete(&self.0, name)
    }

    /// The server marks the id gone first (every address under it answers 404 from then, for good), then deletes
    /// its files.
    fn unshare(&self, id: &ShareId) -> io::Result<()> {
        self.0.unshare(&id.to_string())
    }
}

// ---- Which notes ----------------------------------------------------------------------------------------------

/// What `note` is in the journal: a day page `(date, None)`, a stem of one `(date, Some(name))`, or neither.
pub fn journal_day(pile: &PileDir, note: &Path) -> Option<(jiff::civil::Date, Option<String>)> {
    if note.parent()? != pile.days() {
        return None;
    }
    let stem = note.file_stem()?.to_str()?;
    let (date, name) = match stem.split_once('.') {
        Some((date, name)) if !name.is_empty() => (date, Some(name.to_owned())),
        Some(_) => return None,
        None => (stem, None),
    };
    let date = jiff::civil::Date::strptime("%Y-%m-%d", date).ok()?;
    Some((date, name))
}

/// `note` relative to the pile, with `/`.
pub fn relative(pile: &PileDir, note: &Path) -> String {
    note.strip_prefix(pile.root())
        .unwrap_or(note)
        .to_string_lossy()
        .replace('\\', "/")
}

/// A note's title on its page: a day page's date ("Saturday, 31 October 2026"), a stem's
/// "<name> · <date>", else its file name without `.md`.
pub fn title_of(pile: &PileDir, note: &Path) -> String {
    match journal_day(pile, note) {
        Some((date, None)) => crate::pad::day_title(date),
        Some((date, Some(name))) => format!("{name} · {}", crate::pad::day_title(date)),
        None => note
            .file_stem()
            .map_or_else(|| "Note".to_owned(), |s| s.to_string_lossy().into_owned()),
    }
}

/// A note `note` links to, as Share's popover offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub path: PathBuf,
    pub title: String,
    /// Its share at this place, if it has one: its links then work already.
    pub shared: Option<Entry>,
}

/// What finding notes and images by name needs: the folder's notes and images, listed once.
pub struct Folder {
    root: PathBuf,
    days: PathBuf,
    notes: Vec<crate::links::Note>,
    images: crate::images::Names,
}

impl Folder {
    pub fn list(pile: &PileDir) -> Folder {
        let root = pile.root().to_path_buf();
        Folder {
            notes: crate::links::list_notes(&root),
            images: crate::images::Names::scan(&root),
            days: pile.days(),
            root,
        }
    }

    /// The file a link from `note` leads to, if it's a note in the pile.
    fn note_of(&self, note: &Path, link: &NoteLink) -> Option<PathBuf> {
        use crate::links::{Follow, Target};
        if link.target.is_empty() {
            return None;
        }
        let target = if link.wiki {
            Target::Wiki(link.target.clone())
        } else {
            Target::Path(link.target.clone())
        };
        let dir = note.parent().unwrap_or(&self.root);
        match crate::links::resolve(
            &target,
            Some(note),
            dir,
            &self.root,
            &self.days,
            Some(&self.notes),
        ) {
            Follow::Open(path)
                if path.starts_with(&self.root)
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("md")) =>
            {
                Some(path)
            }
            _ => None,
        }
    }

    /// The file an image `note` shows is, if there is one.
    fn image_of(&self, note: &Path, image: &ImageRef) -> Option<PathBuf> {
        let r = crate::images::Ref {
            target: image.src.clone(),
            wiki: image.wiki,
            at: 0..0,
        };
        let dir = note.parent().unwrap_or(&self.root);
        match crate::images::resolve(&r, dir, &self.root, Some(&self.images)) {
            crate::images::Target::File(path) => Some(path),
            _ => None,
        }
    }
}

/// The notes `text` (the note at `note`) links to, each once, without itself.
pub fn linked(
    pile: &PileDir,
    folder: &Folder,
    note: &Path,
    text: &str,
    registry: &Registry,
    place: &str,
) -> Vec<Linked> {
    let body = &text[pile_markdown::events::body_start(text)..];
    let mut out: Vec<Linked> = Vec::new();
    for link in pile_share::scan(body).links {
        let Some(path) = folder.note_of(note, &link) else {
            continue;
        };
        if path == note || out.iter().any(|l| l.path == path) {
            continue;
        }
        let shared = registry.of(&relative(pile, &path), place).cloned();
        out.push(Linked {
            title: title_of(pile, &path),
            path,
            shared,
        });
    }
    out
}

// ---- Sharing --------------------------------------------------------------------------------------------------

/// A share asked for in the sheet.
pub struct Request {
    pub note: PathBuf,
    /// The note's text as on screen.
    pub text: String,
    /// Linked notes ticked to share too.
    pub also: Vec<PathBuf>,
    pub index: bool,
}

/// An image of the page, prepared: its shared name and size, and its bytes; `None` when it can't be shared.
type Prepared = Option<(SharedImage, Vec<u8>)>;

/// What a page links to and shows, as `pile` finds them: links to notes shared (or being shared) here become
/// `../<id>/`, images are read and prepared (`pile_share::images`), code is coloured as the page colours it.
struct PileResolver<'a> {
    note: &'a Path,
    folder: &'a Folder,
    /// Shared notes (relative) by id: this place's shares and those being made now.
    shared: &'a HashMap<String, ShareId>,
    pile: &'a PileDir,
    highlighter: Option<&'a dyn Highlighter>,
    /// Images prepared so far, by source file.
    images: RefCell<HashMap<PathBuf, Prepared>>,
}

impl Resolve for PileResolver<'_> {
    fn note(&self, link: &NoteLink) -> Option<String> {
        let path = self.folder.note_of(self.note, link)?;
        let id = self.shared.get(&relative(self.pile, &path))?;
        Some(format!("../{id}/"))
    }

    fn image(&self, image: &ImageRef) -> Option<SharedImage> {
        let path = self.folder.image_of(self.note, image)?;
        let mut images = self.images.borrow_mut();
        let prepared = images.entry(path.clone()).or_insert_with(|| {
            let bytes = std::fs::read(&path).ok()?;
            let prepared = pile_share::images::prepare(&bytes).ok()?;
            let shared = SharedImage {
                file: prepared.file_name(),
                width: prepared.width,
                height: prepared.height,
            };
            Some((shared, prepared.bytes))
        });
        prepared.as_ref().map(|(shared, _)| shared.clone())
    }

    fn code(&self, lang: Option<&str>, code: &str) -> Vec<(Range<usize>, u8)> {
        self.highlighter.map_or_else(Vec::new, |h| {
            h.highlight(lang, code)
                .into_iter()
                .map(|(r, class)| (r, class as u8))
                .collect()
        })
    }
}

/// Renders and publishes `request`'s note and the linked notes ticked with it, linked ones first (so the main
/// page's links work the moment it's up), and remembers each. Returns the main note's share.
pub fn share(
    pile: &PileDir,
    place: &Place,
    request: &Request,
    highlighter: Option<&dyn Highlighter>,
    now: i64,
) -> io::Result<Entry> {
    let folder = Folder::list(pile);
    let mut registry = Registry::load(pile);
    let mut shared: HashMap<String, ShareId> = registry
        .shares
        .iter()
        .filter(|e| e.place == place.name)
        .map(|e| (e.note.clone(), e.id))
        .collect();
    let mut notes: Vec<(PathBuf, String, ShareId)> = Vec::new();
    for note in request.also.iter().chain(std::iter::once(&request.note)) {
        let rel = relative(pile, note);
        let id = match shared.get(&rel) {
            Some(id) => *id,
            None => ShareId::random()?,
        };
        shared.insert(rel.clone(), id);
        if !notes.iter().any(|(_, r, _)| *r == rel) {
            notes.push((note.clone(), rel, id));
        }
    }
    let mut main = None;
    for (note, rel, id) in notes {
        let text = if note == request.note {
            request.text.clone()
        } else {
            std::fs::read_to_string(&note)?
        };
        let title = title_of(pile, &note);
        let url = place.publisher.page_url(&id);
        // The main note as the sheet says; a note shared with it keeps its own choice.
        let index = if note == request.note {
            request.index
        } else {
            registry.of(&rel, &place.name).is_some_and(|e| e.index)
        };
        let resolver = PileResolver {
            note: &note,
            folder: &folder,
            shared: &shared,
            pile,
            highlighter,
            images: RefCell::default(),
        };
        let page = pile_share::render_page(
            &text,
            &PageOptions {
                title: &title,
                url: Some(&url),
                index,
            },
            &resolver,
        );
        let mut images: Vec<(String, Vec<u8>)> = Vec::new();
        for (shared, bytes) in resolver.images.into_inner().into_values().flatten() {
            if !images.iter().any(|(f, _)| *f == shared.file) {
                images.push((shared.file, bytes));
            }
        }
        images.sort_by(|a, b| a.0.cmp(&b.0));
        let bundle = Bundle {
            id,
            page: page.html.into_bytes(),
            images,
            title: title.clone(),
            index,
            updated: now,
        };
        publish::publish(place.publisher.as_ref(), &bundle)?;
        let entry = Entry {
            note: rel,
            id,
            title,
            url,
            place: place.name.clone(),
            index,
            updated: now,
        };
        registry.put(entry.clone());
        // Remembered as each goes up, so a failure part-way leaves what's up updatable.
        registry.save(pile)?;
        if note == request.note {
            main = Some(entry);
        }
    }
    main.ok_or_else(|| io::Error::other("nothing was shared"))
}

/// Takes share `id` down for good and forgets it.
pub fn unshare(pile: &PileDir, place: &Place, id: ShareId) -> io::Result<()> {
    place.publisher.unshare(&id)?;
    let mut registry = Registry::load(pile);
    registry.shares.retain(|e| e.id != id);
    registry.save(pile)
}

/// A share as Settings lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: ShareId,
    pub title: String,
    pub url: String,
    /// The note it is, when this device shared it.
    pub note: Option<String>,
    pub updated: Option<i64>,
}

/// Every share at `place`: what the publisher holds (so shares made on another device show too), named from
/// this device's registry. Shares the publisher no longer holds are forgotten.
pub fn list(pile: &PileDir, place: &Place) -> io::Result<Vec<Listed>> {
    let held = publish::shares(place.publisher.as_ref())?;
    let mut registry = Registry::load(pile);
    let before = registry.shares.len();
    registry
        .shares
        .retain(|e| e.place != place.name || held.iter().any(|(id, _)| *id == e.id));
    if registry.shares.len() != before {
        registry.save(pile)?;
    }
    let mut listed: Vec<Listed> = held
        .into_iter()
        .map(|(id, manifest)| {
            let entry = registry.shares.iter().find(|e| e.id == id);
            Listed {
                id,
                title: entry
                    .map(|e| e.title.clone())
                    .or_else(|| manifest.as_ref().map(|m| m.title.clone()))
                    .unwrap_or_else(|| "Untitled".into()),
                url: place.publisher.page_url(&id),
                note: entry.map(|e| e.note.clone()),
                updated: entry
                    .map(|e| e.updated)
                    .or_else(|| manifest.as_ref().map(|m| m.updated)),
            }
        })
        .collect();
    listed.sort_by(|a, b| {
        b.updated
            .cmp(&a.updated)
            .then_with(|| a.title.cmp(&b.title))
    });
    Ok(listed)
}

// ---- Settings: what's shared ----------------------------------------------------------------------------------

/// What Settings shows of shares: listed off the UI thread when Settings first draws, and again after an unshare.
#[derive(Default)]
struct SharedList {
    listed: Option<Result<Vec<Listed>, String>>,
    loading: bool,
    /// The share whose Unshare was clicked once: the row asks before deleting.
    confirming: Option<ShareId>,
    note: Option<(String, bool)>,
}

impl Global for SharedList {}

/// A place set by a test, used instead of the pile's own (`use_place`).
struct PlaceOverride(Place);

impl Global for PlaceOverride {}

/// Shares go to `place` from now on, whatever the pile syncs through: for tests that hold the
/// publisher to see the popover while it works.
#[doc(hidden)]
pub fn use_place(place: Place, cx: &mut App) {
    cx.set_global(PlaceOverride(place));
}

/// This app's place for shares.
pub fn current_place(cx: &App) -> (PileDir, Place) {
    let pile = crate::windows::pile(cx);
    let place = match cx.try_global::<PlaceOverride>() {
        Some(o) => o.0.clone(),
        None => place(&pile, crate::sync::connection(cx).as_ref()),
    };
    (pile, place)
}

/// Lists shares again (Settings, after a share or an unshare), and every window's Share button
/// reads again whether its note is shared.
pub fn refresh(cx: &mut App) {
    shares_changed(cx);
    if cx.try_global::<SharedList>().is_some_and(|l| l.loading) {
        return;
    }
    cx.default_global::<SharedList>().loading = true;
    let (pile, place) = current_place(cx);
    let task = cx.background_spawn(async move { list(&pile, &place).map_err(|e| e.to_string()) });
    cx.spawn(async move |cx| {
        let listed = task.await;
        cx.update(|cx| {
            let list = cx.default_global::<SharedList>();
            list.listed = Some(listed);
            list.loading = false;
            // Listing forgets shares the place no longer holds.
            shares_changed(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Every window's Share button reads again whether its note is shared (its dot).
fn shares_changed(cx: &mut App) {
    for w in crate::windows::pads(cx) {
        w.pad.update(cx, |pad, cx| pad.read_shared(cx));
    }
}

fn unshare_listed(id: ShareId, cx: &mut App) {
    let (pile, place) = current_place(cx);
    {
        let list = cx.default_global::<SharedList>();
        list.confirming = None;
        list.note = Some(("Unsharing…".into(), false));
    }
    let task =
        cx.background_spawn(async move { unshare(&pile, &place, id).map_err(|e| e.to_string()) });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            cx.default_global::<SharedList>().note = Some(match result {
                Ok(()) => ("Unshared. The link no longer opens anything.".into(), false),
                Err(e) => (format!("Couldn't unshare: {e}"), true),
            });
            refresh(cx);
        });
    })
    .detach();
}

/// Settings → Shared: every page shared, with Copy link and Unshare.
pub fn shared_section(style: &Style, _window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    use crate::settings_page::{
        danger_button, fact, group, row_item, secondary, section, text_button,
    };
    if cx
        .try_global::<SharedList>()
        .is_none_or(|l| l.listed.is_none() && !l.loading)
    {
        refresh(cx);
    }
    let p = style.palette;
    let list = cx.default_global::<SharedList>();
    let confirming = list.confirming;
    let note = list.note.clone();
    let mut section = section(
        style,
        "Shared",
        "Notes you shared as web pages. Anyone with a link can read its page, Cloudflare included; Unshare deletes it.",
    );
    match &list.listed {
        None => section = section.child(fact(style, "Looking…", p.muted)),
        Some(Err(e)) => {
            section = section.child(fact(
                style,
                format!("Couldn't list what's shared: {e}"),
                p.danger,
            ))
        }
        Some(Ok(listed)) if listed.is_empty() => {
            section = section.child(fact(
                style,
                "Nothing shared yet. File → Share… in a note publishes it as a web page.",
                p.muted,
            ));
        }
        Some(Ok(listed)) => {
            let rows = listed
                .iter()
                .map(|share| {
                    let id = share.id;
                    let url = share.url.clone();
                    let under: (SharedString, Hsla) = (share.url.clone().into(), p.muted);
                    let control = if confirming == Some(id) {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(fact(style, "Delete this page?", p.danger))
                            .child(
                                danger_button(
                                    ("shared-unshare-yes", row_key(id)),
                                    "Unshare",
                                    style,
                                )
                                .on_click(move |_: &ClickEvent, _, cx| unshare_listed(id, cx)),
                            )
                            .child(
                                text_button(
                                    ("shared-unshare-no", row_key(id)),
                                    "Cancel",
                                    p.accent,
                                    style,
                                )
                                .on_click(
                                    |_: &ClickEvent, _, cx| {
                                        cx.default_global::<SharedList>().confirming = None;
                                        cx.refresh_windows();
                                    },
                                ),
                            )
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                secondary(("shared-copy", row_key(id)), "Copy link", style)
                                    .on_click(move |_: &ClickEvent, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            url.clone(),
                                        ));
                                        cx.default_global::<SharedList>().note =
                                            Some(("Link copied.".into(), false));
                                        cx.refresh_windows();
                                    }),
                            )
                            .child(
                                danger_button(("shared-unshare", row_key(id)), "Unshare", style)
                                    .on_click(move |_: &ClickEvent, _, cx| {
                                        cx.default_global::<SharedList>().confirming = Some(id);
                                        cx.refresh_windows();
                                    }),
                            )
                    };
                    let label = div().flex().flex_col().child(share.title.clone()).children(
                        share
                            .note
                            .as_ref()
                            .filter(|n| *n != &format!("{}.md", share.title))
                            .map(|n| fact(style, n.clone(), p.muted)),
                    );
                    row_item(style, label, Some(under), Some(control.into_any_element()))
                        .into_any_element()
                })
                .collect();
            section = section.child(group(style, rows));
        }
    }
    section
        .children(
            note.map(|(text, problem)| fact(style, text, if problem { p.danger } else { p.ink })),
        )
        .into_any_element()
}

/// A row's element ids: a share's first eight bytes.
fn row_key(id: ShareId) -> usize {
    let b = id.bytes();
    usize::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

#[cfg(test)]
mod tests;
