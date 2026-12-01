//! Rendering snapshots of tricky notes (`tests/snapshots/*.html`; `UPDATE_SNAPSHOTS=1` writes them anew, then read
//! the diff), and the rules a page must keep whatever the note says.

use super::*;
use crate::page::{PageOptions, render as page};

/// Two notes shared (`Garden`, `Seed list`), images under `assets/`, code highlighted as one keyword class.
struct Shared;

impl Resolve for Shared {
    fn note(&self, link: &NoteLink) -> Option<String> {
        let name = link
            .target
            .trim_end_matches(".md")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .replace("%20", " ");
        match name.as_str() {
            "Garden" => Some("../gardenaaaaaaaaaaaaaaaaaa/".into()),
            "Seed list" => Some("../seedsaaaaaaaaaaaaaaaaaaa/".into()),
            _ => None,
        }
    }

    fn image(&self, image: &ImageRef) -> Option<SharedImage> {
        let name = image.src.rsplit('/').next().unwrap_or("");
        match name {
            "fern.jpg" => Some(SharedImage {
                file: format!("{}.jpg", "ab".repeat(16)),
                width: 1600,
                height: 1200,
            }),
            "map.png" => Some(SharedImage {
                file: format!("{}.png", "cd".repeat(16)),
                width: 800,
                height: 400,
            }),
            _ => None,
        }
    }

    fn code(&self, _lang: Option<&str>, code: &str) -> Vec<(Range<usize>, u8)> {
        code.find("fn")
            .map(|at| vec![(at..at + 2, 4)])
            .unwrap_or_default()
    }
}

fn html(markdown: &str) -> String {
    body_html(markdown, &Shared)
}

/// Compares `actual` with the snapshot `name`, or writes it under `UPDATE_SNAPSHOTS=1`.
fn snapshot(name: &str, actual: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(format!("{name}.html"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "no snapshot {}: run with UPDATE_SNAPSHOTS=1",
            path.display()
        )
    });
    assert_eq!(
        actual, expected,
        "snapshot {name} differs: run with UPDATE_SNAPSHOTS=1 and read the diff"
    );
}

#[test]
fn snapshot_tables() {
    snapshot(
        "tables",
        &html(
            "| Plant | Water | Light |\n|:------|:-----:|------:|\n| Fern | **daily** | shade |\n| Cactus `x` | ==rarely== | [[Garden\\|full sun]] |\n| Moss | <u>misted</u> | dim |\n",
        ),
    );
}

#[test]
fn snapshot_task_lists() {
    snapshot(
        "tasks",
        &html(
            "- [ ] Buy compost\n- [x] Repot the ~~fern~~ fig\n  - [ ] Water it\n  - plain under a task\n- not a task\n\n1. [x] Loose\n\n2. [ ] items\n",
        ),
    );
}

#[test]
fn snapshot_code() {
    snapshot(
        "code",
        &html(
            "Inline `a < b && c` code.\n\n```rust\nfn main() {\n    println!(\"<hi>\");\n}\n```\n\n    indented <code>\n\n```math\nx^2 + y^2\n```\n\nAnd $e^{i\\pi}$ inline.\n",
        ),
    );
}

#[test]
fn snapshot_highlights() {
    snapshot(
        "highlights",
        &html(
            "Plain ==yellow== and <mark style=\"background: #BBFABB\">green</mark> and <mark style=\"background:#FFB8EB\">pink</mark>.\n\nH<sub>2</sub>O and x<sup>2</sup>, an unpaired </mark> stays source, and <span>other HTML</span> too.\n",
        ),
    );
}

#[test]
fn snapshot_links() {
    snapshot(
        "links",
        &html(
            "See [[Garden]], [[Garden#Spring beds|the beds]], [[Seed list]] and [[Private journal]].\n\nMarkdown: [garden](../notes/Garden.md), [seeds](<Seed list.md#Tomatoes>), [diary](diary.md), [top](#walk-notes), [nowhere](#missing).\n\nWeb: <https://example.org/a?b=1&c=2>, www.example.com, https://example.net/x, mail@example.com, <hi@example.org>.\n\nNot web: [js](javascript:alert(1)), [file](file:///etc/passwd), [app](obsidian://open?vault=x).\n\n## Walk notes\n",
        ),
    );
}

#[test]
fn snapshot_images() {
    snapshot(
        "images",
        &html(
            "![A fern by the door](assets/fern.jpg)\n\n![[map.png|400]]\n\n![[map.png]]\n\n![[IMG_2024-05-01 at home.heic]]\n\n![missing picture](assets/gone.png)\n\nInline <img src=\"assets/fern.jpg\" width=\"200\" alt=\"small fern\"> tag.\n\n<img src=\"assets/map.png\">\n\n![remote](https://example.org/cat.png)\n",
        ),
    );
}

#[test]
fn snapshot_headings_with_links() {
    snapshot(
        "headings",
        &html(
            "# Spring beds\n\n## Beds near [[Garden]]\n\n### `code` & *style*\n\nSetext\n======\n\n## Spring beds\n\n## Beds near [[Garden]]\n\nJump to [[#Beds near Garden]] or [[#Spring beds]].\n",
        ),
    );
}

#[test]
fn snapshot_obsidian_style() {
    snapshot(
        "obsidian",
        &html(
            "> A quote with [[Garden|a link]]\n> and a second line\n\n- [[Oct 01, 2024]] is a day: plain text.\n- [[.work]] is a stem: plain text.\n- [[notes/Garden]] by path.\n- [[Garden#^block-id]] a block.\n\n<!-- a private aside -->\n\nText with an <!-- inline aside --> in it.\n\n#\n\n-\n\n---\n\nEnd.\n",
        ),
    );
}

#[test]
fn snapshot_page() {
    let note = "---\ntags: [secret]\ncreated: 2024-05-01\n---\nThe beds by the wall get morning sun, so the ferns go there.\nTomatoes need more.\n\n## Plan\n\n- [ ] Dig\n";
    let page = page(
        note,
        &PageOptions {
            title: "Spring <garden>",
            url: Some("https://pile.example/p/x/"),
            index: false,
        },
        &Shared,
    );
    snapshot("page", &page.html);
}

// ---- Rules -------------------------------------------------------------------------------------------------------

#[test]
fn nothing_the_note_writes_becomes_markup() {
    let evil = "<script>alert(1)</script>\n\nText <img src=x onerror=alert(1)> and <a href=\"javascript:alert(1)\">x</a>.\n\n[x](javascript:alert(1)) [y](\"onmouseover=alert(1)) ![z\" onerror=\"alert(1)](assets/fern.jpg)\n\n# Head {onclick=alert(1)}\n\n<iframe src=\"https://evil.example\"></iframe>\n\n<style>body{display:none}</style>\n";
    let out = html(evil);
    for bad in [
        "<script",
        "<iframe",
        "<style",
        "href=\"javascript",
        "onerror=\"",
        " onclick",
        "<img src=\"x\"",
    ] {
        assert!(!out.contains(bad), "{bad} in:\n{out}");
    }
    // The source shows, escaped.
    assert!(out.contains("&lt;script&gt;"), "{out}");
}

#[test]
fn frontmatter_never_reaches_the_page() {
    let note = "---\nauthor: Someone\nlocation: home\n---\nHello.\n";
    let out = page(
        note,
        &PageOptions {
            title: "Hello",
            url: None,
            index: false,
        },
        &Shared,
    )
    .html;
    assert!(
        !out.contains("Someone") && !out.contains("location"),
        "{out}"
    );
}

#[test]
fn search_engines_are_told_no_unless_chosen() {
    let no = page(
        "Hi.\n",
        &PageOptions {
            title: "Hi",
            url: None,
            index: false,
        },
        &Shared,
    )
    .html;
    assert!(no.contains("<meta name=\"robots\" content=\"noindex, nofollow\">"));
    let yes = page(
        "Hi.\n",
        &PageOptions {
            title: "Hi",
            url: None,
            index: true,
        },
        &Shared,
    )
    .html;
    assert!(!yes.contains("noindex"));
}

#[test]
fn a_page_has_no_javascript_and_fetches_nothing_from_elsewhere() {
    let out = page(
        "Hello ![x](assets/fern.jpg) [web](https://example.org)\n",
        &PageOptions {
            title: "x",
            url: None,
            index: false,
        },
        &Shared,
    )
    .html;
    assert!(!out.contains("<script"));
    assert!(
        !out.contains("src=\"http") && !out.contains("@import") && !out.contains("url("),
        "{out}"
    );
}

#[test]
fn the_preview_is_the_first_lines() {
    let s = scan(
        "# Title\n\nFirst line\nsecond line with [[Garden]].\n\n```\ncode is not prose\n```\n\nMore.\n",
    );
    assert_eq!(s.description, "First line second line with Garden. More.");
    assert!(s.starts_with_title);
    let long = scan(&"word ".repeat(200));
    assert!(
        long.description.chars().count() <= DESCRIPTION + 1 && long.description.ends_with('…'),
        "{}",
        long.description
    );
}

#[test]
fn a_scan_finds_linked_notes_and_shown_images_once() {
    let s = scan(
        "[[Garden]] [[Garden]] [x](notes/A%20b.md#Part) [[#Own heading]] [w](https://example.org) ![](assets/fern.jpg) ![[map.png|200]] <img src=\"assets/fern.jpg\"> ![](https://example.org/c.png)\n",
    );
    assert_eq!(
        s.links,
        vec![
            NoteLink {
                target: "Garden".into(),
                wiki: true,
                heading: None
            },
            NoteLink {
                target: "notes/A%20b.md".into(),
                wiki: false,
                heading: Some("Part".into())
            },
            NoteLink {
                target: String::new(),
                wiki: true,
                heading: Some("Own heading".into())
            },
        ]
    );
    assert_eq!(
        s.images,
        vec![
            ImageRef {
                src: "assets/fern.jpg".into(),
                wiki: false
            },
            ImageRef {
                src: "map.png".into(),
                wiki: true
            }
        ]
    );
}

#[test]
fn links_to_names_beyond_ascii_are_notes() {
    // Short names with a letter across their fourth byte, where `www.` is looked for.
    let s = scan("[a](Café.md) [b](日本語.md) [c](Ödön.md) [d](wwwé) [e](über.md)\n");
    let targets: Vec<&str> = s.links.iter().map(|l| l.target.as_str()).collect();
    assert_eq!(
        targets,
        ["Café.md", "日本語.md", "Ödön.md", "wwwé", "über.md"]
    );
    // The page has them too, rendered rather than the plain paragraphs a panic falls back to.
    let out = html("**Links** to [a](Café.md) and [w](WWW.example.org/é)\n");
    assert!(out.contains("<strong>Links</strong>"), "{out}");
    assert!(out.contains("href=\"http://WWW.example.org/é\""), "{out}");
}

#[test]
fn slugs_are_githubs() {
    assert_eq!(slug("Spring beds"), "spring-beds");
    assert_eq!(slug("spring-beds"), "spring-beds");
    assert_eq!(slug("  `code` & *style*!"), "code--style");
    assert_eq!(slug("Été 2026"), "été-2026");
    assert_eq!(slug("???"), "section");
    assert_eq!(
        anchors(&["A".into(), "a".into(), "A".into()]),
        ["a", "a-1", "a-2"]
    );
}

#[test]
fn bare_markers_read_as_the_editor_reads_them() {
    // A lone `#` or `-` is text in pile (W2), not an empty heading or item.
    let out = html("#\n\n-\n");
    assert!(!out.contains("<h1") && !out.contains("<li"), "{out}");
}
