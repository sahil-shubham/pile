//! Images in notes: finding them, keeping them, and reading them to show.
//!
//! An image dropped or pasted into a note is copied into the folder's `assets/`, named by its
//! content (`assets/<16 hex of BLAKE3>.<ext>`), and the note gets a plain relative link to it. So
//! the original can be moved, renamed or cleaned away (screenshots' temporary folder, the
//! Desktop) and the note still shows it; the same image dropped twice is stored once.
//!
//! References are found in the forms a journal has: Markdown's `![alt](path)`, Obsidian's
//! `![[name.png]]` (`![[folder/name.png|500]]`) and Typora's `<img src=… style="zoom:50%">`. A
//! reference is looked for next to the note, then from the folder's root (Obsidian's links are
//! vault-relative), then by file name anywhere in the folder, so a note or an image that moved
//! still finds its picture; a path with a `#fragment` (Typora's `image.png#center`) that leads
//! nowhere as written is looked for without it. pile never rewrites a link to do this: your bytes
//! stay as you wrote them.
//!
//! [`Source`] is pile's [`ImageSource`] for the editor (docs/PLAN-editor.md E6): it reads a
//! file's size and DPI from its header and decodes it to the size it's drawn at, both on the
//! editor's background executor.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::{RenderImage, SharedString, Size, size};
use pile_editor::{ImageInfo, ImageSize, ImageSource, Length};
use pulldown_cmark::{Event, Options, Parser, Tag};

/// File extensions treated as images: what a dropped file must have to be embedded, and what an
/// Obsidian `![[…]]` must point at (it embeds notes too).
pub const EXTENSIONS: [&str; 10] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "svg",
];

/// The folder images are copied into, under the window's root.
pub const ASSETS: &str = "assets";

/// The longest side, in device pixels, an image is decoded at to be shown. Bigger images are
/// scaled down when decoded, so a preview never holds more than ~6 MB.
pub const MAX_DECODED: u32 = 1600;

/// How old the list of image names may be before a missing image lists them again.
const NAMES_FRESH: Duration = Duration::from_secs(10);

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// An image reference in a line, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub target: String,
    /// `![[…]]`: relative to the root, not the note.
    pub wiki: bool,
    /// Where it's written in the line, in bytes.
    pub at: Range<usize>,
}

/// The image references in one line of Markdown, in order.
pub fn refs(line: &str) -> Vec<Ref> {
    let mut found: Vec<Ref> = Vec::new();
    for (event, range) in Parser::new_ext(line, Options::empty()).into_offset_iter() {
        if let Event::Start(Tag::Image { dest_url, .. }) = event
            && !dest_url.is_empty()
        {
            found.push(Ref {
                target: dest_url.to_string(),
                wiki: false,
                at: range,
            });
        }
    }
    let mut rest = 0;
    while let Some(open) = line[rest..].find("![[") {
        let start = rest + open + 3;
        let Some(close) = line[start..].find("]]") else {
            break;
        };
        let inner = &line[start..start + close];
        // `name.png|500` (a width) and `name.png#…` (a part) both name `name.png`.
        let target = inner.split(['|', '#']).next().unwrap_or("").trim();
        if is_image(Path::new(target)) {
            found.push(Ref {
                target: target.to_owned(),
                wiki: true,
                at: rest + open..start + close + 2,
            });
        }
        rest = start + close + 2;
    }
    found.sort_by_key(|r| r.at.start);
    found
}

/// The image of `line` the caret at byte `caret` is on, or else the nearest to it; between two
/// equally near, the one before the caret (the one just written past).
pub fn nearest(line: &str, caret: usize) -> Option<Ref> {
    refs(line).into_iter().min_by_key(|r| {
        if caret < r.at.start {
            r.at.start - caret
        } else {
            caret.saturating_sub(r.at.end)
        }
    })
}

/// Where a reference leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    /// On the web; not loaded (a journal shouldn't call out to the network to show a page).
    Remote(String),
    /// Nowhere to be found, under its name either.
    Missing(String),
}

/// Image files under a folder by file name (lowercased: macOS's file system ignores case), for
/// references whose path no longer leads anywhere.
#[derive(Clone, Debug, Default)]
pub struct Names(HashMap<String, PathBuf>);

impl Names {
    /// Lists the images under `root` (the same walk as quick open: hidden folders and what
    /// `.gitignore` excludes are skipped). Names only; nothing is read.
    pub fn scan(root: &Path) -> Self {
        let mut names = HashMap::new();
        for entry in pile_core::files::walk(root, 20_000) {
            if is_image(&entry.path)
                && let Some(name) = entry.path.file_name().and_then(|n| n.to_str())
            {
                names
                    .entry(name.to_lowercase())
                    .or_insert_with(|| root.join(&entry.path));
            }
        }
        Names(names)
    }

    pub fn insert(&mut self, path: &Path) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            self.0.insert(name.to_lowercase(), path.to_path_buf());
        }
    }

    fn get(&self, name: &str) -> Option<&PathBuf> {
        self.0.get(&name.to_lowercase())
    }
}

/// Where `r`, in a note in `note_dir`, under the window's `root`, leads. Without `names` (not
/// listed yet) a reference that only its name could find is `Missing` for now.
pub fn resolve(r: &Ref, note_dir: &Path, root: &Path, names: Option<&Names>) -> Target {
    locate(r, note_dir, root, |name| names?.get(name).cloned())
}

/// [`resolve`], with `by_name` finding a file by its name when its path leads nowhere. As
/// written first; then, if the target has a `#`, without what follows the first one (row 108:
/// Typora's `image.png#center`). A `#` that's part of the name is written `%23`, which is decoded
/// only after the split.
fn locate(
    r: &Ref,
    note_dir: &Path,
    root: &Path,
    mut by_name: impl FnMut(&str) -> Option<PathBuf>,
) -> Target {
    let raw = r.target.trim();
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Target::Remote(raw.to_owned());
    }
    let found = find(raw, r.wiki, note_dir, root, &mut by_name).or_else(|| {
        let (path, _) = raw.split_once('#')?;
        find(path, r.wiki, note_dir, root, &mut by_name)
    });
    match found {
        Some(path) => Target::File(path),
        None => Target::Missing(raw.to_owned()),
    }
}

fn find(
    target: &str,
    wiki: bool,
    note_dir: &Path,
    root: &Path,
    by_name: &mut impl FnMut(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if target.is_empty() {
        return None;
    }
    let decoded = crate::links::percent_decode(target);
    let target = decoded.strip_prefix("file://").unwrap_or(&decoded);
    let path = Path::new(target);
    let candidates: Vec<PathBuf> = if path.is_absolute() {
        vec![path.to_path_buf()]
    } else if wiki {
        vec![root.join(path), note_dir.join(path)]
    } else {
        vec![note_dir.join(path), root.join(path)]
    };
    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Some(crate::links::normalize(&found));
    }
    by_name(path.file_name()?.to_str()?).filter(|p| p.is_file())
}

/// Copies `bytes` into `root/assets/`, named by their content, unless they're already there.
/// Returns the stored file.
pub fn store(root: &Path, bytes: &[u8], extension: &str) -> io::Result<PathBuf> {
    let hash = blake3::hash(bytes).to_hex();
    let extension = match extension.to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_owned(),
        "tif" => "tiff".to_owned(),
        other => other.to_owned(),
    };
    let path = root
        .join(ASSETS)
        .join(format!("{}.{extension}", &hash[..16]));
    if !path.is_file() {
        std::fs::create_dir_all(path.parent().expect("assets has a parent"))?;
        pile_core::save::write_atomic(&path, bytes)?;
    }
    Ok(path)
}

/// Copies the image file at `source` into `root/assets/` (see `store`).
pub fn store_file(root: &Path, source: &Path) -> io::Result<PathBuf> {
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("png");
    store(root, &std::fs::read(source)?, extension)
}

/// The Markdown that embeds `image` in a note in `note_dir`: `![alt](relative/path)`, with the
/// path in `<…>` if it has spaces.
pub fn link(note_dir: &Path, image: &Path, alt: &str) -> String {
    let alt: String = alt.chars().filter(|c| !matches!(c, '[' | ']')).collect();
    format!("![{alt}]({})", crate::links::destination(note_dir, image))
}

/// An image reference as the editor hands it over, read: where it leads and the size it asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Embed {
    pub r: Ref,
    pub width: Option<Length>,
    pub height: Option<Length>,
    /// `style="zoom:50%"`; 1 when not asked.
    pub zoom: f32,
}

impl Embed {
    /// `reference`, the source of one image as written: `![alt](dest)`, `![[name.png|500]]`
    /// (`|500x300` for both sides) or `<img src=… width=… height=… style="zoom:…">`. `None` if it
    /// isn't an image reference.
    pub fn parse(reference: &str) -> Option<Embed> {
        let reference = reference.trim();
        if let Some(embed) = img_tag(reference) {
            return Some(embed);
        }
        let r = refs(reference).into_iter().next()?;
        let (mut width, mut height) = (None, None);
        if r.wiki {
            let inner = &reference[r.at.start + 3..r.at.end - 2];
            if let Some((_, last)) = inner.rsplit_once('|') {
                let last = last.trim();
                let (w, h) = match last.split_once('x') {
                    Some((w, h)) => (w, Some(h)),
                    None => (last, None),
                };
                if let Ok(w) = w.parse::<u32>() {
                    width = Some(Length::Points(w as f32));
                    height = h
                        .and_then(|h| h.parse::<u32>().ok())
                        .map(|h| Length::Points(h as f32));
                }
            }
        }
        Some(Embed {
            r,
            width,
            height,
            zoom: 1.,
        })
    }
}

/// An `<img>` tag's source and size: `width` and `height` attributes in pixels (points) or
/// percent of the column, overridden by the same in its `style`, and `zoom` there (Typora writes
/// `style="zoom:50%;"` when an image is resized).
fn img_tag(tag: &str) -> Option<Embed> {
    let rest = tag
        .get(4..)
        .filter(|_| tag[..4].eq_ignore_ascii_case("<img"))?;
    if !rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>') {
        return None;
    }
    let attrs = attributes(rest);
    let attr = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
    let src = attr("src").filter(|s| !s.trim().is_empty())?;
    let mut width = attr("width").and_then(html_length);
    let mut height = attr("height").and_then(html_length);
    let mut zoom = 1.;
    for declaration in attr("style").unwrap_or("").split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match property.trim().to_ascii_lowercase().as_str() {
            "width" => width = html_length(value).or(width),
            "height" => height = html_length(value).or(height),
            "zoom" => {
                let factor = match value.strip_suffix('%') {
                    Some(percent) => percent.trim().parse::<f32>().ok().map(|p| p / 100.),
                    None => value.parse::<f32>().ok(),
                };
                if let Some(factor) = factor.filter(|f| f.is_finite() && *f > 0.) {
                    zoom = factor;
                }
            }
            _ => {}
        }
    }
    Some(Embed {
        r: Ref {
            target: src.trim().to_owned(),
            wiki: false,
            at: 0..tag.len(),
        },
        width,
        height,
        zoom,
    })
}

/// A tag's attributes after its name, names lowercased, in order: `a="x" b='y' c=z d`.
fn attributes(mut s: &str) -> Vec<(String, &str)> {
    let mut attrs = Vec::new();
    loop {
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if s.is_empty() || s.starts_with('>') {
            return attrs;
        }
        let name_len = s
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(s.len());
        if name_len == 0 {
            // A stray `=`.
            s = &s[1..];
            continue;
        }
        let name = s[..name_len].to_ascii_lowercase();
        s = s[name_len..].trim_start();
        let mut value = "";
        if let Some(after) = s.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let end = after[1..].find(quote).map_or(after.len(), |e| e + 1);
                    value = &after[1..end];
                    s = after.get(end + 1..).unwrap_or("");
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_ascii_whitespace() || c == '>')
                        .unwrap_or(after.len());
                    value = &after[..end];
                    s = &after[end..];
                }
            }
        }
        attrs.push((name, value));
    }
}

/// An HTML or CSS length: `500`, `500px` (CSS pixels are points) or `50%`.
fn html_length(value: &str) -> Option<Length> {
    let value = value.trim();
    let (number, percent) = match value.strip_suffix('%') {
        Some(n) => (n, true),
        None => (value.strip_suffix("px").unwrap_or(value), false),
    };
    let n = number
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.)?;
    Some(if percent {
        Length::Percent(n)
    } else {
        Length::Points(n)
    })
}

/// pile's images for the editor (docs/PLAN-editor.md E6): references in a note in `note_dir`,
/// under the window's `root`. Its calls read files, so the editor makes them on its background
/// executor.
pub struct Source {
    note_dir: PathBuf,
    root: PathBuf,
    /// The images under the root by name, listed when a reference first needs them and again
    /// when one is missing and the list is older than `NAMES_FRESH`.
    names: Mutex<Option<(Arc<Names>, Instant)>>,
    /// Brings images the pile's other devices have here, while this device syncs.
    fetcher: FetcherSlot,
}

impl Source {
    pub fn new(note_dir: PathBuf, root: PathBuf) -> Source {
        Source {
            note_dir,
            root,
            names: Mutex::new(None),
            fetcher: FetcherSlot::default(),
        }
    }

    /// Asks `fetcher`'s fetcher, whichever is in it at the time, for references that lead nowhere here.
    pub fn with_fetcher(self, fetcher: FetcherSlot) -> Source {
        Source { fetcher, ..self }
    }

    fn fetcher(&self) -> Option<Arc<Fetcher>> {
        self.fetcher.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// An image pile just stored, so a reference to it is found by name before the next listing.
    pub fn insert(&self, path: &Path) {
        if let Some((names, _)) = self
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            Arc::make_mut(names).insert(path);
        }
    }

    /// Where `r` leads.
    pub fn resolve(&self, r: &Ref) -> Target {
        locate(r, &self.note_dir, &self.root, |name| self.by_name(name))
    }

    fn by_name(&self, name: &str) -> Option<PathBuf> {
        let mut names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((listed, at)) = names.as_ref() {
            if let Some(found) = listed.get(name).filter(|p| p.is_file()) {
                return Some(found.clone());
            }
            if at.elapsed() < NAMES_FRESH {
                return None;
            }
        }
        let listed = Arc::new(Names::scan(&self.root));
        let found = listed.get(name).cloned();
        *names = Some((listed, Instant::now()));
        found
    }

    /// What a reference that leads nowhere here shows when the pile's other devices have its file
    /// (`pile_sync::files`): it's being brought here, or they can't be reached. `None` when this
    /// device doesn't sync, or no device has it.
    fn away(&self, r: &Ref) -> Option<ImageInfo> {
        let fetcher = self.fetcher()?;
        let raw = r.target.trim();
        let mut targets = vec![raw];
        if let Some((path, _)) = raw.split_once('#') {
            targets.push(path);
        }
        let mut everywhere = None;
        for target in targets.into_iter().filter(|t| !t.is_empty()) {
            let decoded = crate::links::percent_decode(target);
            let path = Path::new(decoded.strip_prefix("file://").unwrap_or(&decoded));
            let candidates = if path.is_absolute() {
                vec![path.to_path_buf()]
            } else if r.wiki {
                vec![self.root.join(path), self.note_dir.join(path)]
            } else {
                vec![self.note_dir.join(path), self.root.join(path)]
            };
            for candidate in candidates {
                if let Some(rel) = fetcher.rel(&crate::links::normalize(&candidate))
                    && let Some(info) = fetcher.ask(&rel)
                {
                    return Some(info);
                }
            }
            // By name, as `find` does for files here (Obsidian's `![[x.png]]`).
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let all = everywhere.get_or_insert_with(|| fetcher.everywhere());
            let found = all.iter().find(|rel: &&String| {
                rel.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(name))
            });
            if let Some(rel) = found.cloned()
                && let Some(info) = fetcher.ask(&rel)
            {
                return Some(info);
            }
        }
        None
    }
}

impl ImageSource for Source {
    fn info(&self, reference: &str) -> ImageInfo {
        let Some(embed) = Embed::parse(reference) else {
            return ImageInfo::Unreadable(format!("not an image: {reference}").into());
        };
        match self.resolve(&embed.r) {
            Target::Remote(url) => ImageInfo::Remote(url.into()),
            Target::Missing(target) => self
                .away(&embed.r)
                .unwrap_or_else(|| ImageInfo::Missing(target.into())),
            Target::File(path) => match header(&path) {
                Ok(size) => ImageInfo::Size(ImageSize {
                    width: embed.width,
                    height: embed.height,
                    zoom: embed.zoom,
                    ..size
                }),
                Err(error) => ImageInfo::Unreadable(error.into()),
            },
        }
    }

    fn load(
        &self,
        reference: &str,
        max: Size<u32>,
        private: bool,
    ) -> Result<Arc<RenderImage>, SharedString> {
        let embed = Embed::parse(reference).ok_or("not an image")?;
        match self.resolve(&embed.r) {
            Target::File(path) => {
                if let Some(fetcher) = self.fetcher() {
                    fetcher.shown(&path);
                }
                decode_to(&path, max, private).map_err(SharedString::from)
            }
            Target::Remote(url) => Err(format!("on the web, not loaded: {url}").into()),
            Target::Missing(target) => Err(format!("not found: {target}").into()),
        }
    }
}

/// The pile's store and keys, opened when a fetch first needs them.
pub type Open = dyn Fn() -> io::Result<(Box<dyn pile_sync::Store>, pile_sync::Keys)> + Send + Sync;

/// The store and keys, once opened.
type Opened = Arc<(Box<dyn pile_sync::Store>, pile_sync::Keys)>;

/// Brings files the pile's other devices have here when a page shows them (`pile_sync::files`),
/// one fetch per file at a time, each on a thread of its own. `sync` installs one while this
/// device is connected, in the slot its pages' sources share ([`FetcherSlot`]).
pub struct Fetcher {
    pile: pile_core::PileDir,
    open: Box<Open>,
    /// Fetched files are kept under this (`pile_sync::files::fetch`).
    cap: u64,
    /// Whether which fetched file was shown last matters (`Keep::OnView`): it goes last.
    on_view: bool,
    /// Told when a fetch ends, from its thread: pages ask about their images again.
    done: Box<dyn Fn() + Send + Sync>,
    opened: Mutex<Option<Opened>>,
    fetches: Mutex<Fetches>,
}

#[derive(Default)]
struct Fetches {
    running: std::collections::HashSet<String>,
    /// Couldn't be fetched; asked again after the next sync ([`Fetcher::retry`]).
    failed: std::collections::HashSet<String>,
}

/// Where an app's [`Fetcher`] is, shared by its pages' sources; empty while it doesn't sync.
pub type FetcherSlot = Arc<Mutex<Option<Arc<Fetcher>>>>;

impl Fetcher {
    pub fn new(
        pile: pile_core::PileDir,
        open: Box<Open>,
        keep: pile_sync::files::Keep,
        done: Box<dyn Fn() + Send + Sync>,
    ) -> Fetcher {
        let (cap, on_view) = match keep {
            pile_sync::files::Keep::Everything => (u64::MAX, false),
            pile_sync::files::Keep::OnView { cap } => (cap, true),
        };
        Fetcher {
            pile,
            open,
            cap,
            on_view,
            done,
            opened: Mutex::new(None),
            fetches: Mutex::default(),
        }
    }

    /// Files that couldn't be fetched are tried again when next asked about; `true` if there
    /// were any.
    pub fn retry(&self) -> bool {
        let mut fetches = self.fetches.lock().unwrap_or_else(PoisonError::into_inner);
        !std::mem::take(&mut fetches.failed).is_empty()
    }

    fn store(&self) -> io::Result<Opened> {
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(both) = opened.as_ref() {
            return Ok(both.clone());
        }
        let both = Arc::new((self.open)()?);
        *opened = Some(both.clone());
        Ok(both)
    }

    /// `path` relative to the pile, `/`-separated, if it's in it.
    fn rel(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(self.pile.root()).ok()?;
        let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        Some(parts?.join("/")).filter(|r| !r.is_empty())
    }

    fn everywhere(&self) -> Vec<String> {
        match self.store() {
            Ok(both) => pile_sync::files::elsewhere_all(&self.pile, &both.1),
            Err(_) => Vec::new(),
        }
    }

    /// What `rel` shows if another device has it: a fetch is started unless one is running or
    /// it failed since the last sync.
    fn ask(self: &Arc<Self>, rel: &str) -> Option<ImageInfo> {
        let both = self.store().ok()?;
        pile_sync::files::elsewhere(&self.pile, &both.1, rel)?;
        let mut fetches = self.fetches.lock().unwrap_or_else(PoisonError::into_inner);
        if fetches.failed.contains(rel) {
            return Some(ImageInfo::Offline);
        }
        if fetches.running.insert(rel.to_owned()) {
            let (this, rel) = (self.clone(), rel.to_owned());
            std::thread::spawn(move || {
                let (store, keys) = (&both.0, &both.1);
                let fetched = pile_sync::files::fetch(&this.pile, store.as_ref(), keys, &rel, this.cap);
                let mut fetches = this.fetches.lock().unwrap_or_else(PoisonError::into_inner);
                fetches.running.remove(&rel);
                if let Err(error) = fetched {
                    eprintln!("pile: couldn't get {rel} from the other devices: {error}");
                    fetches.failed.insert(rel);
                }
                drop(fetches);
                (this.done)();
            });
        }
        Some(ImageInfo::Fetching)
    }

    /// Notes that the file at `path` is being shown, where which was shown last decides what's
    /// let go first.
    fn shown(&self, path: &Path) {
        if !self.on_view {
            return;
        }
        if let (Some(rel), Ok(both)) = (self.rel(path), self.store()) {
            pile_sync::files::shown(&self.pile, &both.1, &rel);
        }
    }
}

/// The image at `path`'s size in pixels and at its DPI, from its header, stamped with the file's
/// identity; nothing is decoded. An image that couldn't be decoded within `MAX_PIXELS` is
/// refused ("too large").
pub fn header(path: &Path) -> Result<ImageSize, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let stamp = stamp(path, &file);
    let mut reader = BufReader::new(file);
    let dpi = dpi(&mut reader).ok().flatten();
    reader.rewind().map_err(|e| e.to_string())?;
    let reader = image::ImageReader::new(reader)
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let jpeg = reader.format() == Some(image::ImageFormat::Jpeg);
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    // A JPEG is decoded at down to 1/8 of each side.
    let least = if jpeg {
        u64::from(width.div_ceil(8)) * u64::from(height.div_ceil(8))
    } else {
        u64::from(width) * u64::from(height)
    };
    if least > MAX_PIXELS {
        return Err(too_large(width, height));
    }
    Ok(ImageSize {
        stamp,
        ..ImageSize::at_dpi(size(width, height), dpi.unwrap_or(size(72., 72.)))
    })
}

/// What the editor knows `file` (open at `path`) by: its path, length and modification time, so
/// the stamp changes when the file is written again.
fn stamp(path: &Path, file: &File) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    path.hash(&mut hasher);
    if let Ok(meta) = file.metadata() {
        meta.len().hash(&mut hasher);
        meta.modified().ok().hash(&mut hasher);
    }
    hasher.finish()
}

fn too_large(width: u32, height: u32) -> String {
    format!(
        "too large: {width} × {height} pixels (pile shows images up to {} megapixels)",
        MAX_PIXELS / 1_000_000
    )
}

/// A PNG's or JPEG's DPI, as macOS's ImageIO reads it (probed with `sips`): EXIF's resolution
/// first, then PNG's `pHYs` or JFIF's density when given in inches or centimetres. `None` when
/// the file doesn't say, or isn't either.
fn dpi(r: &mut (impl Read + Seek)) -> io::Result<Option<Size<f32>>> {
    let mut magic = [0; 8];
    r.read_exact(&mut magic)?;
    if magic == *b"\x89PNG\r\n\x1a\n" {
        png_dpi(r)
    } else if magic[..2] == [0xFF, 0xD8] {
        r.seek(SeekFrom::Start(2))?;
        jpeg_dpi(r)
    } else {
        Ok(None)
    }
}

/// Metadata blocks larger than this aren't read for a resolution.
const MAX_METADATA: u32 = 1 << 16;

fn png_dpi(r: &mut (impl Read + Seek)) -> io::Result<Option<Size<f32>>> {
    let mut phys = None;
    loop {
        let mut head = [0; 8];
        r.read_exact(&mut head)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        match &head[4..] {
            b"pHYs" if len == 9 => {
                let mut body = [0; 9];
                r.read_exact(&mut body)?;
                let x = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let y = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                // Unit 1 is the metre; 0 gives only the pixels' aspect.
                if body[8] == 1 && x > 0 && y > 0 {
                    phys = Some(size(
                        round_dpi(x as f32 * 0.0254),
                        round_dpi(y as f32 * 0.0254),
                    ));
                }
                r.seek(SeekFrom::Current(4))?;
            }
            b"eXIf" if len <= MAX_METADATA => {
                let mut body = vec![0; len as usize];
                r.read_exact(&mut body)?;
                if let Some(dpi) = exif_dpi(&body) {
                    return Ok(Some(dpi));
                }
                r.seek(SeekFrom::Current(4))?;
            }
            // Resolution comes before the pixels.
            b"IDAT" | b"IEND" => return Ok(phys),
            _ => {
                r.seek(SeekFrom::Current(i64::from(len) + 4))?;
            }
        }
    }
}

fn jpeg_dpi(r: &mut (impl Read + Seek)) -> io::Result<Option<Size<f32>>> {
    let mut jfif = None;
    loop {
        let mut byte = [0; 1];
        r.read_exact(&mut byte)?;
        if byte[0] != 0xFF {
            return Ok(jfif);
        }
        let mut marker = 0xFF;
        while marker == 0xFF {
            r.read_exact(&mut byte)?;
            marker = byte[0];
        }
        match marker {
            // Markers without a length.
            0x01 | 0xD0..=0xD8 => continue,
            // The image data, or its end: the metadata is behind.
            0xD9 | 0xDA => return Ok(jfif),
            _ => {}
        }
        let mut len = [0; 2];
        r.read_exact(&mut len)?;
        let len = u16::from_be_bytes(len).saturating_sub(2);
        if !matches!(marker, 0xE0 | 0xE1) {
            r.seek(SeekFrom::Current(i64::from(len)))?;
            continue;
        }
        let mut body = vec![0; usize::from(len)];
        r.read_exact(&mut body)?;
        if marker == 0xE1
            && let Some(tiff) = body.strip_prefix(b"Exif\0\0")
            && let Some(dpi) = exif_dpi(tiff)
        {
            return Ok(Some(dpi));
        }
        if marker == 0xE0
            && let Some(jf) = body.strip_prefix(b"JFIF\0")
            && jf.len() >= 7
        {
            let x = f32::from(u16::from_be_bytes([jf[3], jf[4]]));
            let y = f32::from(u16::from_be_bytes([jf[5], jf[6]]));
            let per_inch = match jf[2] {
                1 => Some(1.),
                2 => Some(2.54),
                _ => None,
            };
            if let Some(scale) = per_inch.filter(|_| x > 0. && y > 0.) {
                jfif = Some(size(round_dpi(x * scale), round_dpi(y * scale)));
            }
        }
    }
}

/// The resolution in an EXIF (TIFF) block's first directory: `XResolution` and `YResolution` in
/// `ResolutionUnit`s (2 inches, the default; 3 centimetres).
fn exif_dpi(tiff: &[u8]) -> Option<Size<f32>> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let b = tiff.get(at..at + 2)?;
        Some(if big {
            u16::from_be_bytes([b[0], b[1]])
        } else {
            u16::from_le_bytes([b[0], b[1]])
        })
    };
    let u32_at = |at: usize| {
        let b = tiff.get(at..at + 4)?;
        Some(if big {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        })
    };
    let rational = |at: usize| {
        let offset = u32_at(at)? as usize;
        let (n, d) = (u32_at(offset)?, u32_at(offset + 4)?);
        (n > 0 && d > 0).then(|| n as f32 / d as f32)
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let (mut x, mut y, mut per_inch) = (None, None, 1.);
    for i in 0..usize::from(u16_at(ifd)?) {
        let entry = ifd + 2 + i * 12;
        match u16_at(entry)? {
            0x011A => x = rational(entry + 8),
            0x011B => y = rational(entry + 8),
            0x0128 if u16_at(entry + 8)? == 3 => per_inch = 2.54,
            _ => {}
        }
    }
    Some(size(round_dpi(x? * per_inch), round_dpi(y? * per_inch)))
}

/// To a tenth: a 144-dpi screenshot's `pHYs` says 5,669 pixels a metre, which is 143.99.
fn round_dpi(dpi: f32) -> f32 {
    (dpi * 10.).round() / 10.
}

/// A decoded image, ready to paint: one frame in BGRA, at most `MAX_DECODED` on its long side.
pub struct Decoded {
    pub image: std::sync::Arc<gpui_kit::RenderImage>,
    /// What private mode shows instead (`crate::private`): the image at a few pixels a side, drawn
    /// as blocks, so a page still has a picture where it had one and nothing in it can be made out.
    pub mosaic: std::sync::Arc<gpui_kit::RenderImage>,
    /// The size it was decoded at, in device pixels.
    pub width: u32,
    pub height: u32,
}

impl Decoded {
    /// The image to paint, the mosaic in private mode.
    pub fn shown(&self, private: bool) -> std::sync::Arc<gpui_kit::RenderImage> {
        if private {
            self.mosaic.clone()
        } else {
            self.image.clone()
        }
    }
}

/// Blocks across the mosaic's long side, and each block's size in its pixels: small enough to keep
/// nothing legible, drawn large so the blocks stay sharp when it's scaled up.
const MOSAIC_BLOCKS: u32 = 12;
const MOSAIC_BLOCK: u32 = 8;

/// The most pixels one image is decoded into: 50 megapixels, 200 MB as RGBA. That covers an 8K
/// screenshot (33 MP) and a 48 MP phone photo. A JPEG is decoded at about the size it's drawn
/// (`jpeg_decoder`'s scaled IDCT, at 1/2, 1/4 or 1/8 a side), so only that size counts; a bigger
/// image is refused as too large before any of its pixels are made.
pub const MAX_PIXELS: u64 = 50_000_000;

/// What a decoder may allocate for one image (`image::Limits::max_alloc`, jpeg-decoder's decoding
/// buffer): `MAX_PIXELS` at 16 bits a channel, with room.
const MAX_ALLOC: u64 = 512 << 20;

/// What the decodes running at once may hold, counting a decode's pixels twice (the decoded
/// image and its RGBA copy). A decode waits until it fits, so a page of big images is decoded a
/// few at a time on the background threads rather than all at once.
const DECODING_BUDGET: u64 = 768 << 20;

/// Bytes held by the decodes running at once, under a budget.
struct Gate {
    held: Mutex<u64>,
    freed: Condvar,
    budget: u64,
}

static DECODING: Gate = Gate::new(DECODING_BUDGET);

impl Gate {
    const fn new(budget: u64) -> Gate {
        Gate {
            held: Mutex::new(0),
            freed: Condvar::new(),
            budget,
        }
    }

    /// Waits until `bytes` (at most the whole budget) fit, and holds them until the pass drops.
    fn enter(&self, bytes: u64) -> Pass<'_> {
        let bytes = bytes.min(self.budget);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        while *held + bytes > self.budget {
            held = self
                .freed
                .wait(held)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *held += bytes;
        Pass { gate: self, bytes }
    }
}

struct Pass<'a> {
    gate: &'a Gate,
    bytes: u64,
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        *self
            .gate
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner) -= self.bytes;
        self.gate.freed.notify_all();
    }
}

/// Reads and decodes the image at `path`, scaled down to fit `MAX_DECODED`. For a background
/// thread.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let max = size(MAX_DECODED, MAX_DECODED);
    let image = shrink(read_scaled(path, max)?, max);
    let (width, height) = (image.width(), image.height());
    Ok(Decoded {
        mosaic: render_image(mosaic(&image)),
        image: render_image(image.to_rgba8()),
        width,
        height,
    })
}

/// Reads and decodes the image at `path` to fit in `max` device pixels (never larger than it
/// is), or its mosaic in private mode (D25). For a background thread.
pub fn decode_to(path: &Path, max: Size<u32>, private: bool) -> Result<Arc<RenderImage>, String> {
    if private {
        let image = read_scaled(path, size(MOSAIC_BLOCKS, MOSAIC_BLOCKS))?;
        return Ok(render_image(mosaic(&image)));
    }
    let max = size(max.width.max(1), max.height.max(1));
    Ok(render_image(
        shrink(read_scaled(path, max)?, max).to_rgba8(),
    ))
}

/// `image` scaled down, aspect kept, to fit in `max`.
fn shrink(image: image::DynamicImage, max: Size<u32>) -> image::DynamicImage {
    if image.width() > max.width || image.height() > max.height {
        image.thumbnail(max.width, max.height)
    } else {
        image
    }
}

/// `width` × `height` scaled down, aspect kept, to fit in `max`.
fn fitted(width: u32, height: u32, max: Size<u32>) -> Size<u32> {
    let (mw, mh) = (max.width.max(1), max.height.max(1));
    if width <= mw && height <= mh {
        return size(width, height);
    }
    let scale = (f64::from(mw) / f64::from(width)).min(f64::from(mh) / f64::from(height));
    let side = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    size(side(width), side(height))
}

/// The image at `path`, decoded at the least its codec can and still cover `max` (device
/// pixels): a JPEG at the smallest IDCT scale at least its fitted size, anything else whole.
/// Refused before any pixels are made if that's more than `MAX_PIXELS`; the decoder may allocate
/// at most `MAX_ALLOC`, and the decode waits for room under `DECODING_BUDGET`.
fn read_scaled(path: &Path, max: Size<u32>) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if reader.format() == Some(image::ImageFormat::Jpeg)
        && let Some(image) = read_jpeg(path, max)?
    {
        return Ok(image);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(too_large(width, height));
    }
    let _pass = DECODING.enter(pixels * 8);
    image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())
}

/// A JPEG decoded by `jpeg_decoder` at the smallest IDCT scale covering its fit in `max`. `None`
/// for what it doesn't decode to RGB or grey (CMYK, 16-bit) or can't decode (arithmetic coding),
/// which the `image` crate then decodes whole.
fn read_jpeg(path: &Path, max: Size<u32>) -> Result<Option<image::DynamicImage>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(file));
    if decoder.read_info().is_err() {
        return Ok(None);
    }
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let rgb = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => true,
        jpeg_decoder::PixelFormat::L8 => false,
        _ => return Ok(None),
    };
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let fit = fitted(width, height, max);
    let side = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    let (w, h) = decoder
        .scale(side(fit.width), side(fit.height))
        .map_err(|e| e.to_string())?;
    let (w, h) = (u32::from(w), u32::from(h));
    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_PIXELS {
        return Err(too_large(width, height));
    }
    decoder.set_max_decoding_buffer_size(MAX_ALLOC as usize);
    let _pass = DECODING.enter(pixels * 8);
    let Ok(data) = decoder.decode() else {
        return Ok(None);
    };
    let image = if rgb {
        image::RgbImage::from_raw(w, h, data).map(image::DynamicImage::ImageRgb8)
    } else {
        image::GrayImage::from_raw(w, h, data).map(image::DynamicImage::ImageLuma8)
    };
    image
        .map(Some)
        .ok_or_else(|| "a JPEG shorter than its size".to_owned())
}

/// `image` at `MOSAIC_BLOCKS` across its long side, each pixel drawn as a `MOSAIC_BLOCK` square.
fn mosaic(image: &image::DynamicImage) -> image::RgbaImage {
    let small = image
        .resize(
            MOSAIC_BLOCKS,
            MOSAIC_BLOCKS,
            image::imageops::FilterType::Triangle,
        )
        .to_rgba8();
    image::imageops::resize(
        &small,
        small.width() * MOSAIC_BLOCK,
        small.height() * MOSAIC_BLOCK,
        image::imageops::FilterType::Nearest,
    )
}

/// `rgba` as a frame GPUI paints, which is BGRA.
fn render_image(mut rgba: image::RgbaImage) -> std::sync::Arc<gpui_kit::RenderImage> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frame = image::Frame::new(rgba);
    std::sync::Arc::new(gpui_kit::RenderImage::new(smallvec::smallvec![frame]))
}

#[cfg(test)]
mod tests;
