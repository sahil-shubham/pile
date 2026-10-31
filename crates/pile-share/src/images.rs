//! An image a shared page shows, as the share holds it: decoded, turned upright (a phone photo's orientation is
//! only a tag), scaled to fit `MAX_SIDE` and encoded again, so nothing of the file but its pixels goes: no EXIF,
//! no GPS position, no camera, no original name (it's named by its content's hash). Photos as JPEG, everything
//! else (screenshots, drawings, anything with transparency) as PNG; a GIF goes as it is, to keep moving (its
//! format has no place for a position). What can't be read safely, or at all (SVG, which can hold a script; HEIC),
//! isn't shared: the page shows its description instead.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// The longest side, in pixels: twice the reading column (854 px), so it stays sharp on a Retina screen, and
/// what pile decodes previews at (`pile::images::MAX_DECODED`).
pub const MAX_SIDE: u32 = 1600;

/// JPEG quality for photos: past 80 the difference doesn't show at reading size, and the file stays a few
/// hundred KB.
const JPEG_QUALITY: u8 = 82;

/// The largest GIF passed through as it is; a bigger one is shared as its first frame.
const MAX_GIF: usize = 4 * 1024 * 1024;

/// The most pixels decoded (pile's own limit, `pile::images::MAX_PIXELS`): a bigger image isn't shared.
const MAX_PIXELS: u64 = 50_000_000;

/// An image ready to publish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub bytes: Vec<u8>,
    /// `jpg`, `png` or `gif`.
    pub extension: &'static str,
    pub width: u32,
    pub height: u32,
}

impl Prepared {
    /// Its name beside the page: the first 128 bits of its BLAKE3 hash in hex, and its extension. The same picture
    /// shared twice is one file, and an update uploads only pictures that changed.
    pub fn file_name(&self) -> String {
        let hash = blake3::hash(&self.bytes);
        let hex: String = hash.as_bytes()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("{hex}.{}", self.extension)
    }
}

/// `bytes` (an image file) prepared for a share, or why it can't be shared.
pub fn prepare(bytes: &[u8]) -> Result<Prepared, String> {
    let format =
        image::guess_format(bytes).map_err(|_| "not an image pile can share".to_owned())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 4 + 64 * 1024 * 1024);
    if format == ImageFormat::Gif && bytes.len() <= MAX_GIF {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(too_large(width, height));
        }
        return Ok(Prepared {
            bytes: bytes.to_vec(),
            extension: "gif",
            width,
            height,
        });
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(too_large(width, height));
    }
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    if image.width().max(image.height()) > MAX_SIDE {
        image = image.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let photo = format == ImageFormat::Jpeg
        || (!uses_alpha(&image) && matches!(format, ImageFormat::WebP | ImageFormat::Tiff));
    let (width, height) = (image.width(), image.height());
    let mut out = Vec::new();
    let extension = if photo {
        let rgb = image.to_rgb8();
        JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .encode_image(&rgb)
            .map_err(|e| e.to_string())?;
        "jpg"
    } else {
        let image = if uses_alpha(&image) {
            DynamicImage::ImageRgba8(image.to_rgba8())
        } else {
            DynamicImage::ImageRgb8(image.to_rgb8())
        };
        image
            .write_with_encoder(PngEncoder::new(&mut out))
            .map_err(|e| e.to_string())?;
        "png"
    };
    Ok(Prepared {
        bytes: out,
        extension,
        width,
        height,
    })
}

/// Whether any pixel is less than opaque.
fn uses_alpha(image: &DynamicImage) -> bool {
    image.color().has_alpha() && image.to_rgba8().pixels().any(|p| p.0[3] < 255)
}

fn too_large(width: u32, height: u32) -> String {
    format!("too large to share ({width} × {height})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

    fn png(image: &DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        image.write_with_encoder(PngEncoder::new(&mut out)).unwrap();
        out
    }

    /// A JPEG with an EXIF block holding an orientation (rotate 90°) and a made-up GPS tag's bytes.
    fn jpeg_with_exif(width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                Rgb([200, 30, 30])
            } else {
                Rgb([30, 30, 200])
            }
        });
        let mut plain = Vec::new();
        JpegEncoder::new_with_quality(&mut plain, 90)
            .write_image(&image, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        // Big-endian TIFF: one IFD entry, Orientation (0x0112) = 6 (rotate 90° clockwise), then a marker string.
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
        tiff.extend_from_slice(&[
            0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        tiff.extend_from_slice(b"GPS 51.5007N 0.1246W");
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut out = plain[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&plain[2..]);
        out
    }

    #[test]
    fn a_photo_loses_its_metadata_and_stands_upright() {
        let source = jpeg_with_exif(64, 32);
        assert!(source.windows(4).any(|w| w == b"Exif"));
        let prepared = prepare(&source).unwrap();
        assert_eq!(prepared.extension, "jpg");
        // Rotated by its orientation: 64 × 32 becomes 32 × 64.
        assert_eq!((prepared.width, prepared.height), (32, 64));
        assert!(
            !prepared.bytes.windows(4).any(|w| w == b"Exif"),
            "EXIF left in"
        );
        assert!(
            !prepared.bytes.windows(3).any(|w| w == b"GPS"),
            "GPS left in"
        );
    }

    #[test]
    fn a_big_image_is_scaled_to_fit() {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(4000, 1000, Rgb([10, 120, 60])));
        let prepared = prepare(&png(&image)).unwrap();
        assert_eq!((prepared.width, prepared.height), (MAX_SIDE, 400));
        assert_eq!(prepared.extension, "png");
    }

    #[test]
    fn transparency_stays_png_and_small_images_keep_their_size() {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(40, 30, |x, _| {
            Rgba([0, 0, 0, if x < 20 { 0 } else { 255 }])
        }));
        let prepared = prepare(&png(&image)).unwrap();
        assert_eq!(
            (prepared.width, prepared.height, prepared.extension),
            (40, 30, "png")
        );
        let back = image::load_from_memory(&prepared.bytes).unwrap();
        assert!(back.color().has_alpha());
    }

    #[test]
    fn its_name_is_its_contents_hash() {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, Rgb([1, 2, 3])));
        let a = prepare(&png(&image)).unwrap();
        let b = prepare(&png(&image)).unwrap();
        assert_eq!(a.file_name(), b.file_name());
        let name = a.file_name();
        assert_eq!(name.len(), 32 + 4);
        assert!(
            name.ends_with(".png")
                && name[..32]
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }

    #[test]
    fn what_cant_be_read_safely_isnt_shared() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert!(prepare(svg).is_err());
        assert!(prepare(b"not an image at all").is_err());
    }
}
