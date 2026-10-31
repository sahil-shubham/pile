use std::io::Cursor;

use super::*;

fn targets(line: &str) -> Vec<(String, bool)> {
    refs(line).into_iter().map(|r| (r.target, r.wiki)).collect()
}

#[test]
fn finds_both_kinds_of_reference_in_order() {
    assert_eq!(
        targets("see ![[Pasted image 1.png|500]] and ![a cat](../assets/cat.jpg) then ![[note]]"),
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
    assert_eq!(
        shown(line.len()).as_deref(),
        Some("b.png"),
        "after the second"
    );
    assert_eq!(
        shown(line.find(" ![[").unwrap()).as_deref(),
        Some("b.png"),
        "nearer"
    );
    // Two bytes from each: the one just written past.
    let gap = "![a](a.png)    ![b](b.png)";
    assert_eq!(nearest(gap, 13).map(|r| r.target).as_deref(), Some("a.png"));
    assert_eq!(nearest("no images", 3), None);
}

fn r(target: &str, wiki: bool) -> Ref {
    Ref {
        target: target.into(),
        wiki,
        at: 0..0,
    }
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

/// Row 108: Typora writes `image.png#center`.
#[test]
fn a_fragment_after_the_path_still_finds_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let image = root.join("image.png");
    std::fs::write(&image, b"x").unwrap();
    let find = |target: &str, wiki| resolve(&r(target, wiki), root, root, None);
    assert_eq!(find("image.png#center", false), Target::File(image.clone()));
    assert_eq!(find("image.png#center", true), Target::File(image.clone()));
    assert_eq!(
        find("gone.png#center", false),
        Target::Missing("gone.png#center".into()),
        "named as written"
    );

    // A file whose name has a `#` in it is found as written first.
    let hashed = root.join("shot.png#2");
    std::fs::write(&hashed, b"x").unwrap();
    std::fs::write(root.join("shot.png"), b"x").unwrap();
    assert_eq!(find("shot.png#2", false), Target::File(hashed));

    // By name, as written and then without the fragment.
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let moved = root.join("assets/moved.png");
    std::fs::write(&moved, b"x").unwrap();
    let source = Source::new(root.join("days"), root.to_path_buf());
    assert_eq!(
        source.resolve(&r("old/moved.png#center", false)),
        Target::File(moved)
    );
}

#[test]
fn a_percent_encoded_hash_is_part_of_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let hashed = root.join("a#b.png");
    std::fs::write(&hashed, b"x").unwrap();
    assert_eq!(
        resolve(&r("a%23b.png", false), root, root, None),
        Target::File(hashed)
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

    let drawn = decode_to(&path, size(1000, 1000), false).unwrap();
    assert_eq!(
        (drawn.size(0).width.0, drawn.size(0).height.0),
        (1000, 250),
        "to the size it's drawn at"
    );
    let small = decode_to(&path, size(4000, 4000), false).unwrap();
    assert_eq!(small.size(0).width.0, 3200, "never larger than it is");
}

#[test]
fn private_mode_loads_the_mosaic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    let photo = image::RgbaImage::from_fn(640, 320, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8, 255])
    });
    photo.save(&path).unwrap();
    let source = Source::new(dir.path().to_path_buf(), dir.path().to_path_buf());
    let mosaic = source
        .load("![](photo.png)", size(1280, 640), true)
        .unwrap();
    let (w, h) = (mosaic.size(0).width.0, mosaic.size(0).height.0);
    assert_eq!((w, h), (12 * 8, 6 * 8), "12 blocks across, each 8 pixels");
    let bytes = mosaic.as_bytes(0).unwrap();
    let pixel = |x: i32, y: i32| &bytes[((y * w + x) * 4) as usize..][..4];
    assert_eq!(pixel(0, 0), pixel(7, 7), "a block is one colour");
    let full = source
        .load("![](photo.png)", size(1280, 640), false)
        .unwrap();
    assert_eq!(full.size(0).width.0, 640);
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/images")
        .join(name)
}

/// The fixtures are macOS screenshots of a 24 × 16 pixel corner of a screen: `screencapture` on
/// a 72-dpi display, and the same through `sips -s dpiWidth 144 -s dpiHeight 144` to PNG and
/// JPEG, which writes the header a Retina screenshot has (an `eXIf` with 144 dpi and a `pHYs` of
/// 5,669 pixels a metre; checked against Sahil's own screenshots).
#[test]
fn a_screenshot_shows_at_the_size_it_had_on_screen() {
    let at = |name: &str| {
        let size = header(&fixture(name)).unwrap();
        (size.pixels, size.natural)
    };
    assert_eq!(at("screenshot-144.png"), (size(24, 16), size(12., 8.)));
    assert_eq!(at("screenshot-144.jpg"), (size(24, 16), size(12., 8.)));
    assert_eq!(
        at("screenshot-72.png"),
        (size(24, 16), size(24., 16.)),
        "no resolution given: 72 dpi"
    );
}

/// The PNG chunk or JPEG segment that starts with `tag`, removed.
fn without(bytes: &[u8], tag: &[u8]) -> Vec<u8> {
    let at = bytes.windows(tag.len()).position(|w| w == tag).unwrap();
    if bytes.starts_with(b"\x89PNG") {
        let start = at - 4;
        let len = u32::from_be_bytes(bytes[start..at].try_into().unwrap()) as usize;
        [&bytes[..start], &bytes[start + 12 + len..]].concat()
    } else {
        let start = at - 4;
        let len = u16::from_be_bytes([bytes[start + 2], bytes[start + 3]]) as usize;
        [&bytes[..start], &bytes[start + 2 + len..]].concat()
    }
}

fn dpi_of(bytes: &[u8]) -> Option<Size<f32>> {
    dpi(&mut Cursor::new(bytes)).ok().flatten()
}

/// The order macOS's ImageIO reads a resolution in, probed with `sips -g dpiWidth` on these
/// files changed by hand: EXIF's first, then PNG's `pHYs` or JFIF's density in inches or
/// centimetres (JFIF's "aspect only" says nothing).
#[test]
fn exif_says_the_dpi_first_then_phys_or_jfif() {
    let png = std::fs::read(fixture("screenshot-144.png")).unwrap();
    let dpi144 = Some(size(144., 144.));
    assert_eq!(dpi_of(&png), dpi144);
    let mut phys72 = png.clone();
    let at = phys72.windows(4).position(|w| w == b"pHYs").unwrap() + 4;
    phys72[at..at + 8].copy_from_slice(&[0, 0, 0x0B, 0x13, 0, 0, 0x0B, 0x13]);
    assert_eq!(dpi_of(&phys72), dpi144, "EXIF over pHYs");
    let only_phys = without(&phys72, b"eXIf");
    assert_eq!(dpi_of(&only_phys), Some(size(72., 72.)), "pHYs alone");
    assert_eq!(dpi_of(&without(&only_phys, b"pHYs")), None);

    let jpeg = std::fs::read(fixture("screenshot-144.jpg")).unwrap();
    assert_eq!(dpi_of(&jpeg), dpi144);
    let jfif_only = without(&jpeg, b"Exif\0\0");
    assert_eq!(
        dpi_of(&jfif_only),
        None,
        "sips writes JFIF as aspect only: units 0"
    );
    let jfif = |units: u8, density: u16| {
        let mut bytes = jfif_only.clone();
        let at = bytes.windows(5).position(|w| w == b"JFIF\0").unwrap() + 7;
        bytes[at] = units;
        bytes[at + 1..at + 5]
            .copy_from_slice(&[density.to_be_bytes(), density.to_be_bytes()].concat());
        bytes
    };
    assert_eq!(dpi_of(&jfif(1, 96)), Some(size(96., 96.)));
    assert_eq!(
        dpi_of(&jfif(2, 57)),
        Some(size(144.8, 144.8)),
        "per centimetre"
    );

    // A little-endian EXIF block in centimetres: 57/1 per cm.
    let mut le = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
    le.extend_from_slice(&3u16.to_le_bytes());
    for (tag, kind, value) in [(0x011Au16, 5u16, 50u32), (0x011B, 5, 50), (0x0128, 3, 3)] {
        le.extend_from_slice(&tag.to_le_bytes());
        le.extend_from_slice(&kind.to_le_bytes());
        le.extend_from_slice(&1u32.to_le_bytes());
        le.extend_from_slice(&value.to_le_bytes());
    }
    le.extend_from_slice(&[0; 4]);
    le.extend_from_slice(&57u32.to_le_bytes());
    le.extend_from_slice(&1u32.to_le_bytes());
    assert_eq!(exif_dpi(&le), Some(size(144.8, 144.8)));

    // Nothing to read, or cut short: no DPI, and no panic.
    for bad in [
        &b""[..],
        b"GIF89a",
        &png[..40],
        &jpeg[..30],
        b"II\x2a\x00\xff\xff\xff\xff",
    ] {
        assert_eq!(dpi_of(bad), None);
        assert_eq!(exif_dpi(bad), None);
    }
}

#[test]
fn a_reference_asks_for_its_size_as_obsidian_and_html_write_it() {
    let asked = |reference: &str| {
        let e = Embed::parse(reference).unwrap();
        (e.r.target, e.r.wiki, e.width, e.height, e.zoom)
    };
    use Length::{Percent, Points};
    let png = |s: &str| s.to_owned();
    assert_eq!(
        asked("![[x.png|500]]"),
        (png("x.png"), true, Some(Points(500.)), None, 1.)
    );
    assert_eq!(
        asked("![[x.png|500x300]]"),
        (
            png("x.png"),
            true,
            Some(Points(500.)),
            Some(Points(300.)),
            1.
        )
    );
    assert_eq!(
        asked("![[x.png#crop|500]]"),
        (png("x.png"), true, Some(Points(500.)), None, 1.)
    );
    assert_eq!(
        asked("![[x.png|a cat]]"),
        (png("x.png"), true, None, None, 1.)
    );
    assert_eq!(
        asked("![a cat](../x.png \"title\")"),
        (png("../x.png"), false, None, None, 1.)
    );
    assert_eq!(
        asked("<img src=\"a.png\" width=\"300\" height=200 />"),
        (
            png("a.png"),
            false,
            Some(Points(300.)),
            Some(Points(200.)),
            1.
        )
    );
    assert_eq!(
        asked("<IMG SRC='my shot.png' alt=\"x\" style=\"zoom:50%;\">"),
        (png("my shot.png"), false, None, None, 0.5)
    );
    assert_eq!(
        asked("<img src=a.png width=50% style=\"zoom: 1.5\">"),
        (png("a.png"), false, Some(Percent(50.)), None, 1.5)
    );
    assert_eq!(
        asked("<img width=\"300px\" src=\"a.png\" style=\"width: 120px; height:40px\">"),
        (
            png("a.png"),
            false,
            Some(Points(120.)),
            Some(Points(40.)),
            1.
        ),
        "the style's size over the attributes'"
    );
    for not_an_image in [
        "<img alt=\"no source\">",
        "<image src=\"a.png\">",
        "<b>",
        "![[a note]]",
        "text",
    ] {
        assert_eq!(Embed::parse(not_an_image), None, "{not_an_image}");
    }

    // Through the source: a Retina screenshot at half zoom is a quarter of its pixels.
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture("screenshot-144.png"), dir.path().join("shot.png")).unwrap();
    let source = Source::new(dir.path().to_path_buf(), dir.path().to_path_buf());
    let ImageInfo::Size(shot) = source.info("<img src=\"shot.png\" style=\"zoom:50%;\" />") else {
        panic!("found");
    };
    assert_eq!(shot.fit(700.), size(6., 4.));
    let ImageInfo::Size(wide) = source.info("![[shot.png|500x300]]") else {
        panic!("found");
    };
    assert_eq!(wide.fit(700.), size(500., 300.));
    assert_eq!(wide.fit(250.), size(250., 150.), "capped to the column");
}

/// Row 101.
#[test]
fn missing_remote_and_unreadable_images_say_so_and_a_missing_one_is_found_once_it_appears() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("days")).unwrap();
    let source = Source::new(root.join("days"), root.to_path_buf());
    assert_eq!(
        source.info("![](../assets/later.png)"),
        ImageInfo::Missing("../assets/later.png".into())
    );
    assert_eq!(
        source.info("![](https://example.com/a.png)"),
        ImageInfo::Remote("https://example.com/a.png".into())
    );
    assert!(
        source
            .load("![](https://example.com/a.png)", size(100, 100), false)
            .is_err(),
        "never fetched"
    );
    assert!(
        source
            .load("![](../assets/later.png)", size(100, 100), false)
            .is_err()
    );

    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/broken.png"), b"not a png").unwrap();
    assert!(matches!(
        source.info("![](../assets/broken.png)"),
        ImageInfo::Unreadable(_)
    ));
    assert!(matches!(source.info("<b>"), ImageInfo::Unreadable(_)));

    std::fs::copy(fixture("screenshot-72.png"), root.join("assets/later.png")).unwrap();
    assert!(matches!(
        source.info("![](../assets/later.png)"),
        ImageInfo::Size(_)
    ));
    assert!(
        source
            .load("![](../assets/later.png)", size(100, 100), false)
            .is_ok()
    );
}

/// Row 100: 85 references, each a file's header read for its size and DPI, all within D21's
/// 50 ms to open a page, one after another on a single thread (the editor asks for them in
/// parallel on its background executor). The budget is held on this thread's CPU time: wall time
/// also counts the other test threads and builds sharing the machine, which made this fail under
/// load while pile's own work was unchanged. The wall time is printed beside it.
#[test]
fn eighty_five_references_are_sized_within_the_open_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::create_dir_all(root.join("days")).unwrap();
    let fixtures = [
        "screenshot-144.png",
        "screenshot-72.png",
        "screenshot-144.jpg",
    ];
    let references: Vec<String> = (0..85)
        .map(|i| {
            let from = fixtures[i % fixtures.len()];
            let name = format!(
                "shot {i}.{}",
                Path::new(from).extension().unwrap().to_str().unwrap()
            );
            std::fs::copy(fixture(from), root.join("assets").join(&name)).unwrap();
            match i % 3 {
                0 => format!("![shot](<../assets/{name}>)"),
                1 => format!("![[assets/{name}|400]]"),
                _ => format!(
                    "<img src=\"../assets/{}\" style=\"zoom:50%;\">",
                    name.replace(' ', "%20")
                ),
            }
        })
        .collect();
    let source = Source::new(root.join("days"), root.to_path_buf());
    let started = Instant::now();
    let cpu = thread_cpu();
    let infos: Vec<ImageInfo> = references.iter().map(|r| source.info(r)).collect();
    let spent = thread_cpu() - cpu;
    let took = started.elapsed();
    eprintln!("85 image references sized in {spent:?} of CPU ({took:?} wall)");
    for (reference, info) in references.iter().zip(&infos) {
        assert!(matches!(info, ImageInfo::Size(_)), "{reference}: {info:?}");
    }
    assert!(spent < Duration::from_millis(50), "{spent:?} of CPU");
}

/// CPU time this thread has used: its own work, whatever else the machine runs.
fn thread_cpu() -> Duration {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: plain out-parameter; CLOCK_THREAD_CPUTIME_ID exists on every platform pile builds for.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
    assert_eq!(rc, 0, "clock_gettime(CLOCK_THREAD_CPUTIME_ID)");
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let body = [&kind[..], data].concat();
    [
        &(data.len() as u32).to_be_bytes()[..],
        &body,
        &crc32(&body).to_be_bytes(),
    ]
    .concat()
}

/// A PNG whose header says `width` × `height` (8-bit RGBA) over a few bytes of pixel data: what a
/// highly compressed huge image looks like until it's decoded.
fn huge_png(width: u32, height: u32) -> Vec<u8> {
    let ihdr = [
        &width.to_be_bytes()[..],
        &height.to_be_bytes(),
        &[8, 6, 0, 0, 0],
    ]
    .concat();
    [
        &b"\x89PNG\r\n\x1a\n"[..],
        &png_chunk(b"IHDR", &ihdr),
        &png_chunk(b"IDAT", &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]),
        &png_chunk(b"IEND", &[]),
    ]
    .concat()
}

/// The JPEG fixture with its frame header saying `width` × `height`.
fn huge_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = std::fs::read(fixture("screenshot-144.jpg")).unwrap();
    let sof = bytes.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    bytes[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
    bytes[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
    bytes
}

#[test]
fn an_image_too_large_to_decode_is_refused_before_its_pixels_are_made() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // 400 megapixels, 1.6 GB as RGBA, in 70 bytes.
    std::fs::write(root.join("huge.png"), huge_png(20_000, 20_000)).unwrap();
    // A JPEG even 1/8 of whose sides is more than `MAX_PIXELS`.
    std::fs::write(root.join("huge.jpg"), huge_jpeg(65_000, 65_000)).unwrap();
    let source = Source::new(root.to_path_buf(), root.to_path_buf());
    for name in ["huge.png", "huge.jpg"] {
        let reference = format!("![]({name})");
        let ImageInfo::Unreadable(why) = source.info(&reference) else {
            panic!("{name} is sized");
        };
        assert!(why.starts_with("too large"), "{why}");
        let error = source.load(&reference, size(800, 600), false).unwrap_err();
        assert!(
            error.starts_with("too large"),
            "{error}: refused, not decoded"
        );
        let error = source.load(&reference, size(800, 600), true).unwrap_err();
        assert!(error.starts_with("too large"), "{error}: the mosaic too");
        assert!(matches!(decode(&root.join(name)), Err(e) if e.starts_with("too large")));
    }

    // 400 megapixels a JPEG could decode at 1/8 a side is sized; its pixels are decoded at the
    // size drawn, or refused if the codec can't (this one's data is a 24 × 16 image's).
    std::fs::write(root.join("big.jpg"), huge_jpeg(20_000, 20_000)).unwrap();
    let ImageInfo::Size(big) = source.info("![](big.jpg)") else {
        panic!("sized");
    };
    assert_eq!(big.pixels, size(20_000, 20_000));
    let error = source
        .load("![](big.jpg)", size(800, 600), false)
        .unwrap_err();
    assert!(error.starts_with("too large"), "{error}");
}

#[test]
fn a_jpeg_is_decoded_at_the_scale_it_is_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    let photo = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    });
    photo.save(&path).unwrap();
    let decoded = |max| {
        let image = read_scaled(&path, max).unwrap();
        (image.width(), image.height())
    };
    assert_eq!(
        decoded(size(200, 200)),
        (200, 150),
        "1/8 a side, in the IDCT"
    );
    assert_eq!(decoded(size(400, 400)), (400, 300), "1/4");
    assert_eq!(
        decoded(size(500, 400)),
        (800, 600),
        "the smallest scale covering it"
    );
    assert_eq!(
        decoded(size(4000, 4000)),
        (1600, 1200),
        "never more than it has"
    );
    let shown = decode_to(&path, size(500, 400), false).unwrap();
    assert_eq!((shown.size(0).width.0, shown.size(0).height.0), (500, 375));
    assert_eq!(
        decode_to(&path, size(500, 400), true)
            .unwrap()
            .size(0)
            .width
            .0,
        12 * 8,
        "the mosaic from a 1/8 decode"
    );
}

#[test]
fn decodes_running_at_once_wait_for_room_under_the_budget() {
    let gate = Arc::new(Gate::new(100));
    let first = gate.enter(80);
    let (sent, got) = std::sync::mpsc::channel();
    let waiting = {
        let gate = gate.clone();
        std::thread::spawn(move || {
            let _pass = gate.enter(50);
            sent.send(()).unwrap();
        })
    };
    assert!(
        got.recv_timeout(Duration::from_millis(100)).is_err(),
        "no room until the first is done"
    );
    drop(first);
    got.recv_timeout(Duration::from_secs(5))
        .expect("room once it's done");
    waiting.join().unwrap();
    drop(gate.enter(1_000));
    assert_eq!(
        *gate.held.lock().unwrap(),
        0,
        "more than the budget runs alone"
    );
}

#[test]
fn the_stamp_changes_when_the_file_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    std::fs::copy(fixture("screenshot-72.png"), &path).unwrap();
    let source = Source::new(dir.path().to_path_buf(), dir.path().to_path_buf());
    let stamp = || match source.info("![](a.png)") {
        ImageInfo::Size(size) => size.stamp,
        other => panic!("{other:?}"),
    };
    let first = stamp();
    assert_eq!(stamp(), first, "the same file");

    // The same bytes, written again later.
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(10))
        .unwrap();
    let rewritten = stamp();
    assert_ne!(rewritten, first);

    // Another image of the same size.
    std::fs::copy(fixture("screenshot-144.png"), &path).unwrap();
    assert_ne!(stamp(), rewritten);
}

/// The bucket two devices share: its folder, and how to reach it with the pile's keys.
fn shared(bucket: &Path) -> pile_sync::connection::Connection {
    pile_sync::connection::Connection {
        endpoint: format!("file://{}", bucket.display()),
        key: "05".repeat(32),
        ..Default::default()
    }
}

/// A Mac that knows the phone has `assets/fern.png` and doesn't have it itself: the phone synced
/// it, and the Mac synced keeping only what it shows.
fn fern_on_the_phone() -> (tempfile::TempDir, pile_core::PileDir, pile_sync::connection::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let connection = shared(&root.join("bucket"));
    std::fs::create_dir_all(root.join("bucket")).unwrap();
    let (store, keys) = (connection.store().unwrap(), connection.keys().unwrap());
    let phone = pile_core::PileDir::new(root.join("Phone"), "01J9ZK3Q6V8M2T4N7R1B5C0D9F");
    phone.ensure().unwrap();
    std::fs::create_dir_all(phone.root().join("assets")).unwrap();
    std::fs::copy(fixture("screenshot-144.png"), phone.root().join("assets/fern.png")).unwrap();
    let now = pile_core::time::now();
    pile_sync::Sync::new(&phone, store.as_ref(), &keys, "iPhone").run(&now).unwrap();
    let mac = pile_core::PileDir::new(root.join("Mac"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    mac.ensure().unwrap();
    pile_sync::Sync::new(&mac, store.as_ref(), &keys, "Mac")
        .keep(pile_sync::files::Keep::OnView { cap: pile_sync::files::PHONE_CAP })
        .run(&now)
        .unwrap();
    assert!(!mac.root().join("assets/fern.png").exists(), "kept only what it shows");
    (dir, mac, connection)
}

/// The bucket as `connection` reaches it, but every read waits while `held` and fails while
/// `failing`.
struct Unsteady {
    inner: Box<dyn pile_sync::Store>,
    held: Arc<(Mutex<bool>, Condvar)>,
    failing: Arc<std::sync::atomic::AtomicBool>,
}

impl pile_sync::Store for Unsteady {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let (lock, released) = &*self.held;
        let _held = released
            .wait_while(lock.lock().unwrap(), |held| *held)
            .unwrap();
        if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(io::Error::other("offline"));
        }
        self.inner.get(name)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.inner.list(prefix)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

struct Fetching {
    source: Source,
    fetcher: Arc<Fetcher>,
    held: Arc<(Mutex<bool>, Condvar)>,
    failing: Arc<std::sync::atomic::AtomicBool>,
    ended: std::sync::mpsc::Receiver<()>,
}

impl Fetching {
    fn new(mac: &pile_core::PileDir, connection: pile_sync::connection::Connection, note_dir: PathBuf) -> Fetching {
        let held = Arc::new((Mutex::new(false), Condvar::new()));
        let failing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tell, ended) = std::sync::mpsc::channel();
        let tell = Mutex::new(tell);
        let (h, f) = (held.clone(), failing.clone());
        let fetcher = Arc::new(Fetcher::new(
            mac.clone(),
            Box::new(move || {
                let inner = connection.store()?;
                let store: Box<dyn pile_sync::Store> = Box::new(Unsteady { inner, held: h.clone(), failing: f.clone() });
                Ok((store, connection.keys()?))
            }),
            pile_sync::files::Keep::Everything,
            Box::new(move || tell.lock().unwrap().send(()).unwrap()),
        ));
        let slot = FetcherSlot::default();
        *slot.lock().unwrap() = Some(fetcher.clone());
        let source = Source::new(note_dir, mac.root().to_path_buf()).with_fetcher(slot);
        Fetching { source, fetcher, held, failing, ended }
    }

    fn hold(&self, held: bool) {
        *self.held.0.lock().unwrap() = held;
        self.held.1.notify_all();
    }

    fn ended(&self) {
        self.ended.recv_timeout(Duration::from_secs(20)).expect("the fetch ended");
    }
}

#[test]
fn an_image_on_another_device_is_fetched_once_and_then_shows() {
    let (_dir, mac, connection) = fern_on_the_phone();
    let days = mac.root().join("days");
    let fetching = Fetching::new(&mac, connection, days.clone());
    fetching.hold(true);
    let reference = "![](../assets/fern.png)";
    assert_eq!(fetching.source.info(reference), ImageInfo::Fetching);
    assert_eq!(fetching.source.info(reference), ImageInfo::Fetching, "asked again while it comes");
    assert_eq!(fetching.source.info("![[fern.png]]"), ImageInfo::Fetching, "by name too");
    fetching.hold(false);
    fetching.ended();
    assert!(
        fetching.ended.recv_timeout(Duration::from_millis(300)).is_err(),
        "one fetch for the file, however often it was asked"
    );
    assert!(matches!(fetching.source.info(reference), ImageInfo::Size(_)));
    assert_eq!(
        std::fs::read(mac.root().join("assets/fern.png")).unwrap(),
        std::fs::read(fixture("screenshot-144.png")).unwrap()
    );
    assert_eq!(
        fetching.source.info("![](../assets/nowhere.png)"),
        ImageInfo::Missing("../assets/nowhere.png".into()),
        "a file no device has is missing"
    );
}

#[test]
fn an_image_that_cant_be_fetched_says_its_elsewhere_until_a_sync_lets_it_try_again() {
    let (_dir, mac, connection) = fern_on_the_phone();
    let fetching = Fetching::new(&mac, connection, mac.root().to_path_buf());
    fetching.failing.store(true, std::sync::atomic::Ordering::SeqCst);
    let reference = "![](assets/fern.png)";
    assert_eq!(fetching.source.info(reference), ImageInfo::Fetching);
    fetching.ended();
    assert_eq!(fetching.source.info(reference), ImageInfo::Offline);
    assert_eq!(fetching.source.info(reference), ImageInfo::Offline, "not tried again on every ask");

    fetching.failing.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(fetching.fetcher.retry(), "a sync lets it try again");
    assert_eq!(fetching.source.info(reference), ImageInfo::Fetching);
    fetching.ended();
    assert!(matches!(fetching.source.info(reference), ImageInfo::Size(_)));
}
