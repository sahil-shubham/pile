use super::*;

fn pile() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "test");
    std::fs::create_dir_all(pile.days()).unwrap();
    std::fs::create_dir_all(dir.path().join("notes")).unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    (dir, pile)
}

fn folder_place(pile: &PileDir) -> Place {
    Place {
        publisher: Arc::new(FolderPublisher::new(folder(pile))),
        name: "folder".into(),
        label: String::new(),
    }
}

fn write(pile: &PileDir, rel: &str, text: &str) -> PathBuf {
    let path = pile.root().join(rel);
    std::fs::write(&path, text).unwrap();
    path
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([40, 120, 60]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn page_of(pile: &PileDir, entry: &Entry) -> String {
    std::fs::read_to_string(
        folder(pile)
            .join("p")
            .join(entry.id.to_string())
            .join("index.html"),
    )
    .unwrap()
}

#[test]
fn a_note_is_shared_with_its_images_and_links_to_unshared_notes_are_plain() {
    let (_dir, pile) = pile();
    std::fs::write(pile.root().join("assets/fern.png"), png(40, 20)).unwrap();
    write(&pile, "notes/Seeds.md", "Tomatoes.\n");
    let text = "---\nprivate: yes\n---\nThe fern ![a fern](../assets/fern.png) by [[Seeds]] and [[Nowhere]].\n";
    let note = write(&pile, "notes/Garden.md", text);
    let place = folder_place(&pile);
    let request = Request {
        note: note.clone(),
        text: text.into(),
        also: vec![],
        index: false,
    };
    let entry = share(&pile, &place, &request, None, 1_790_000_000).unwrap();

    assert_eq!(entry.note, "notes/Garden.md");
    assert_eq!(entry.title, "Garden");
    let page = page_of(&pile, &entry);
    assert!(page.contains("<img src=\""), "{page}");
    assert!(
        !page.contains("private: yes") && !page.contains("fern.png"),
        "{page}"
    );
    assert!(
        page.contains("by Seeds and Nowhere"),
        "unshared links are plain text: {page}"
    );
    let files = place.publisher.list(&entry.id.prefix()).unwrap();
    assert_eq!(files.len(), 3, "page, image, manifest: {files:?}");
    assert_eq!(Registry::load(&pile).shares, vec![entry]);
}

#[test]
fn ticked_linked_notes_are_shared_too_and_link_to_each_other() {
    let (_dir, pile) = pile();
    let seeds = write(&pile, "notes/Seeds.md", "Back to [[Garden#Beds]].\n");
    let text = "See [[Seeds]].\n\n## Beds\n";
    let note = write(&pile, "notes/Garden.md", text);
    let place = folder_place(&pile);
    let request = Request {
        note: note.clone(),
        text: text.into(),
        also: vec![seeds.clone()],
        index: false,
    };
    let garden = share(&pile, &place, &request, None, 1).unwrap();
    let registry = Registry::load(&pile);
    let seeds_entry = registry.of("notes/Seeds.md", "folder").unwrap().clone();
    assert!(
        page_of(&pile, &garden).contains(&format!("<a href=\"../{}/\">Seeds</a>", seeds_entry.id))
    );
    assert!(page_of(&pile, &seeds_entry).contains(&format!("<a href=\"../{}/#beds\">", garden.id)));
}

#[test]
fn sharing_again_updates_the_same_page_and_unsharing_deletes_it() {
    let (_dir, pile) = pile();
    let note = write(&pile, "notes/Walk.md", "First.\n");
    let place = folder_place(&pile);
    let first = share(
        &pile,
        &place,
        &Request {
            note: note.clone(),
            text: "First.\n".into(),
            also: vec![],
            index: false,
        },
        None,
        1,
    )
    .unwrap();
    let second = share(
        &pile,
        &place,
        &Request {
            note: note.clone(),
            text: "Second.\n".into(),
            also: vec![],
            index: true,
        },
        None,
        2,
    )
    .unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(first.url, second.url);
    let page = page_of(&pile, &second);
    assert!(
        page.contains("Second.") && !page.contains("noindex"),
        "{page}"
    );
    assert_eq!(list(&pile, &place).unwrap().len(), 1);

    unshare(&pile, &place, second.id).unwrap();
    assert!(list(&pile, &place).unwrap().is_empty());
    assert!(Registry::load(&pile).shares.is_empty());
    assert!(!folder(&pile).join("p").join(second.id.to_string()).exists());
}

#[test]
fn day_pages_are_never_offered_or_shared() {
    let (_dir, pile) = pile();
    let day = write(&pile, "days/2026-10-30.md", "Today I [[Garden]].\n");
    let stem = write(&pile, "days/2026-10-30.work.md", "Work.\n");
    assert!(is_journal(&pile, &day) && is_journal(&pile, &stem));
    let place = folder_place(&pile);
    assert!(
        share(
            &pile,
            &place,
            &Request {
                note: day,
                text: "x".into(),
                also: vec![],
                index: false
            },
            None,
            1
        )
        .is_err()
    );
    let note = write(
        &pile,
        "notes/Garden.md",
        "On [[2026-10-30]] and [[Oct 30, 2026]] and [[Seeds]].\n",
    );
    write(&pile, "notes/Seeds.md", "x\n");
    let text = std::fs::read_to_string(&note).unwrap();
    let offered = linked(
        &pile,
        &Folder::list(&pile),
        &note,
        &text,
        &Registry::default(),
        "folder",
    );
    assert_eq!(
        offered.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(),
        ["Seeds"]
    );
}

#[test]
fn shares_made_elsewhere_are_listed_by_their_title() {
    let (_dir, pile) = pile();
    let place = folder_place(&pile);
    let id = ShareId::random().unwrap();
    let bundle = Bundle {
        id,
        page: b"<p>x</p>".to_vec(),
        images: vec![],
        title: "From the phone".into(),
        index: false,
        updated: 5,
    };
    publish::publish(place.publisher.as_ref(), &bundle).unwrap();
    let listed = list(&pile, &place).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].title.as_str(), listed[0].note.as_ref()),
        ("From the phone", None)
    );
}

/// The page's colours are pile's: `pile_share`'s palettes match `Style`'s and the code colours.
#[test]
fn shared_pages_use_piles_colours() {
    use crate::style::Appearance;
    let hsla = |hex: u32| -> gpui_kit::Hsla { gpui_kit::rgb(hex).into() };
    for (appearance, page) in [
        (Appearance::Light, pile_share::page::LIGHT),
        (Appearance::Dark, pile_share::page::DARK),
    ] {
        let style = Style::for_appearance(appearance, "Menlo".into(), px(9.6), px(16.));
        let p = style.palette;
        assert_eq!(
            [
                hsla(page.paper),
                hsla(page.ink),
                hsla(page.muted),
                hsla(page.faint),
                hsla(page.accent)
            ],
            [p.paper, p.ink, p.muted, p.faint, p.accent]
        );
        let code = pile_editor::code_colours(appearance == Appearance::Dark);
        assert_eq!(page.code.map(hsla), code);
        let tint = style.highlight_tint(crate::highlight::Colour::Yellow);
        assert!((tint.a - page.highlight_alpha).abs() < 1e-6);
    }
}
