//! An `ImageSource` over pile's image fixtures (`crates/pile/tests/fixtures/images/`: Retina screenshots at 144 dpi
//! and one at 72), for the frame bench and the snapshot example: a reference's destination is a file name there.
//! It reads each PNG's size and DPI (`pHYs`) from its header and decodes it on load, as pile's `images::Source`
//! does, so the editor's side runs as in pile without pile's path resolution.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{RenderImage, SharedString, Size, size};
use pile_editor::{ImageInfo, ImageSize, ImageSource};

pub struct FixtureImages {
    dir: PathBuf,
}

impl FixtureImages {
    pub fn new() -> FixtureImages {
        FixtureImages { dir: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../pile/tests/fixtures/images")) }
    }

    fn path(&self, reference: &str) -> Option<PathBuf> {
        let dest = reference.split("](").nth(1)?.trim_end_matches(')');
        let path = self.dir.join(dest);
        path.is_file().then_some(path)
    }
}

/// A PNG's DPI from its `pHYs` chunk, when given in pixels per metre.
fn png_dpi(bytes: &[u8]) -> Option<Size<f32>> {
    let mut at = 8;
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind = &bytes[at + 4..at + 8];
        let data = bytes.get(at + 8..at + 8 + len)?;
        if kind == b"pHYs" && len == 9 && data[8] == 1 {
            let x = u32::from_be_bytes(data[0..4].try_into().ok()?) as f32 * 0.0254;
            let y = u32::from_be_bytes(data[4..8].try_into().ok()?) as f32 * 0.0254;
            return Some(size(x.round(), y.round()));
        }
        if kind == b"IDAT" {
            return None;
        }
        at += 12 + len;
    }
    None
}

impl ImageSource for FixtureImages {
    fn info(&self, reference: &str) -> ImageInfo {
        if let Some(url) = reference.split("](").nth(1).map(|d| d.trim_end_matches(')')).filter(|d| d.starts_with("http")) {
            return ImageInfo::Remote(url.to_owned().into());
        }
        let Some(path) = self.path(reference) else {
            let dest = reference.split("](").nth(1).map_or(reference, |d| d.trim_end_matches(')'));
            return ImageInfo::Missing(dest.to_owned().into());
        };
        let bytes = std::fs::read(&path).unwrap_or_default();
        match image_frames::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map(|r| r.into_dimensions()) {
            Ok(Ok((w, h))) => ImageInfo::Size(ImageSize::at_dpi(size(w, h), png_dpi(&bytes).unwrap_or(size(72., 72.)))),
            _ => ImageInfo::Unreadable("not an image".into()),
        }
    }

    fn load(&self, reference: &str, max: Size<u32>, _private: bool) -> Result<Arc<RenderImage>, SharedString> {
        let path = self.path(reference).ok_or("not found")?;
        let image = image_frames::open(&path).map_err(|e| SharedString::from(e.to_string()))?;
        let image = if image.width() > max.width || image.height() > max.height { image.thumbnail(max.width.max(1), max.height.max(1)) } else { image };
        let mut rgba = image.to_rgba8();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Ok(Arc::new(RenderImage::new(vec![image_frames::Frame::new(rgba)])))
    }
}
