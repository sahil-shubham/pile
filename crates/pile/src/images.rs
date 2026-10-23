//! Images in notes: finding them, keeping them, and decoding one to show.
//!
//! An image dropped or pasted into a note is copied into the folder's `assets/`, named by its
//! content (`assets/<16 hex of BLAKE3>.<ext>`), and the note gets a plain relative link to it. So
//! the original can be moved, renamed or cleaned away (screenshots' temporary folder, the
//! Desktop) and the note still shows it; the same image dropped twice is stored once.
//!
//! References are found in both forms a journal has: Markdown's `![alt](path)` and Obsidian's
//! `![[name.png]]` (`![[folder/name.png|500]]`). A reference is looked for next to the note, then
//! from the folder's root (Obsidian's links are vault-relative), then by file name anywhere in the
//! folder, so a note or an image that moved still finds its picture. pile never rewrites a link
//! to do this: your bytes stay as you wrote them.

use std::collections::HashMap;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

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
#[derive(Debug, Default)]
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
    let raw = r.target.trim();
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Target::Remote(raw.to_owned());
    }
    let decoded = crate::links::percent_decode(raw);
    let target = decoded.strip_prefix("file://").unwrap_or(&decoded);
    let path = Path::new(target);
    let candidates: Vec<PathBuf> = if path.is_absolute() {
        vec![path.to_path_buf()]
    } else if r.wiki {
        vec![root.join(path), note_dir.join(path)]
    } else {
        vec![note_dir.join(path), root.join(path)]
    };
    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Target::File(crate::links::normalize(&found));
    }
    let by_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|name| names?.get(name));
    match by_name {
        Some(found) if found.is_file() => Target::File(found.clone()),
        _ => Target::Missing(raw.to_owned()),
    }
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

/// Reads and decodes the image at `path`, scaled down to fit `MAX_DECODED`. For a background
/// thread.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let image = if image.width().max(image.height()) > MAX_DECODED {
        image.thumbnail(MAX_DECODED, MAX_DECODED)
    } else {
        image
    };
    let small = image
        .resize(
            MOSAIC_BLOCKS,
            MOSAIC_BLOCKS,
            image::imageops::FilterType::Triangle,
        )
        .to_rgba8();
    let mosaic = image::imageops::resize(
        &small,
        small.width() * MOSAIC_BLOCK,
        small.height() * MOSAIC_BLOCK,
        image::imageops::FilterType::Nearest,
    );
    let (width, height) = (image.width(), image.height());
    Ok(Decoded {
        image: render_image(image.to_rgba8()),
        mosaic: render_image(mosaic),
        width,
        height,
    })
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
mod tests {
    use super::*;

    fn targets(line: &str) -> Vec<(String, bool)> {
        refs(line).into_iter().map(|r| (r.target, r.wiki)).collect()
    }

    #[test]
    fn finds_both_kinds_of_reference_in_order() {
        assert_eq!(
            targets(
                "see ![[Pasted image 1.png|500]] and ![a cat](../assets/cat.jpg) then ![[note]]"
            ),
            [
                ("Pasted image 1.png".to_owned(), true),
                ("../assets/cat.jpg".to_owned(), false),
            ],
            "an embedded note isn't an image"
        );
        assert_eq!(
            targets("![x](<with space.png>) and `![y](code.png)`"),
            [("with space.png".to_owned(), false)],
            "angle brackets allow spaces; code isn't a reference"
        );
        assert_eq!(
            targets("![[Assets/shot.png#crop]]"),
            [("Assets/shot.png".to_owned(), true)]
        );
        assert!(targets("no images [here](x.png)").is_empty());
    }

    #[test]
    fn the_image_shown_is_the_one_the_caret_is_on_or_nearest() {
        let line = "![a](a.png) and then ![[b.png]]";
        let shown = |caret| nearest(line, caret).map(|r| r.target);
        assert_eq!(shown(0).as_deref(), Some("a.png"));
        assert_eq!(shown(5).as_deref(), Some("a.png"), "on it");
        assert_eq!(shown(line.len()).as_deref(), Some("b.png"), "after the second");
        assert_eq!(shown(line.find(" ![[").unwrap()).as_deref(), Some("b.png"), "nearer");
        // Two bytes from each: the one just written past.
        let gap = "![a](a.png)    ![b](b.png)";
        assert_eq!(nearest(gap, 13).map(|r| r.target).as_deref(), Some("a.png"));
        assert_eq!(nearest("no images", 3), None);
    }

    #[test]
    fn resolves_next_to_the_note_then_from_the_root_then_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("days")).unwrap();
        std::fs::create_dir_all(root.join("assets/old")).unwrap();
        let here = root.join("days/here.png");
        let moved = root.join("assets/old/Pasted image 1.png");
        std::fs::write(&here, b"x").unwrap();
        std::fs::write(&moved, b"x").unwrap();
        let days = root.join("days");
        let names = Names::scan(root);
        let r = |target: &str, wiki| Ref {
            target: target.into(),
            wiki,
            at: 0..0,
        };

        assert_eq!(
            resolve(&r("here.png", false), &days, root, None),
            Target::File(here)
        );
        assert_eq!(
            resolve(
                &r("assets/old/Pasted%20image%201.png", false),
                &days,
                root,
                None
            ),
            Target::File(moved.clone()),
            "from the root, decoded"
        );
        assert_eq!(
            resolve(
                &r("Assets/Pasted image 1.png", true),
                &days,
                root,
                Some(&names)
            ),
            Target::File(moved.clone()),
            "Obsidian's folder is gone; the name still finds it"
        );
        assert_eq!(
            resolve(&r("pasted IMAGE 1.png", true), &days, root, Some(&names)),
            Target::File(moved),
            "names ignore case, as the file system does"
        );
        assert_eq!(
            resolve(&r("gone.png", false), &days, root, Some(&names)),
            Target::Missing("gone.png".into())
        );
        assert_eq!(
            resolve(&r("https://example.com/a.png", false), &days, root, None),
            Target::Remote("https://example.com/a.png".into())
        );
    }

    #[test]
    fn storing_names_by_content_and_links_relative_to_the_note() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = store(root, b"same bytes", "PNG").unwrap();
        let b = store(root, b"same bytes", "png").unwrap();
        assert_eq!(a, b, "the same image is stored once");
        assert_eq!(a.parent().unwrap(), root.join(ASSETS));
        assert_eq!(a.extension().unwrap(), "png");
        assert_ne!(store(root, b"other", "jpeg").unwrap(), a);

        let note_dir = root.join("days");
        let name = a.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            link(&note_dir, &a, "Screen [shot]"),
            format!("![Screen shot](../assets/{name})")
        );
        assert_eq!(link(root, &a, "x"), format!("![x](assets/{name})"));
        assert_eq!(
            link(&root.join("my notes"), &root.join("my notes/a b.png"), "x"),
            "![x](<a b.png>)"
        );
    }

    #[test]
    fn decoding_scales_big_images_down() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.png");
        image::RgbaImage::from_pixel(3200, 800, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let decoded = decode(&path).unwrap();
        assert_eq!((decoded.width, decoded.height), (MAX_DECODED, 400));
        assert!(decode(&dir.path().join("missing.png")).is_err());
    }
}
