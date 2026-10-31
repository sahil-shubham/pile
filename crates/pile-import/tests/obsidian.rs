//! Importing small made-up vaults, one per case `docs/research/import-obsidian.md` §5 and §8 name:
//! where each file lands, what's said about it, which links change and to what, and that the
//! vault is never written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::civil::date;
use pile_core::PileDir;
use pile_core::doc::Doc;
use pile_import::plan::{Kind, Why};
use pile_import::{Options, Plan, plan, report};

const WRITER: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";

struct Fixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    pile: PathBuf,
}

fn vault(files: &[(&str, &[u8])]) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let vault = root.join("Second Brain");
    for (rel, bytes) in files {
        let path = vault.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::create_dir_all(&vault).unwrap();
    Fixture {
        vault,
        pile: root.join("Pile"),
        _dir: dir,
    }
}

impl Fixture {
    fn plan(&self) -> Plan {
        plan(&self.vault, &self.pile, &Options::default()).unwrap()
    }

    fn plan_with(&self, options: &Options) -> Plan {
        plan(&self.vault, &self.pile, options).unwrap()
    }

    fn apply(&self, plan: &Plan) -> pile_import::Done {
        let pile = PileDir::new(&self.pile, WRITER);
        let now = "2026-10-31T10:00:00[Europe/Berlin]".parse().unwrap();
        pile_import::apply(plan, &pile, &now, &mut |_, _| {}).unwrap()
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.pile.join(rel)).unwrap()
    }
}

/// Where each file goes: vault path → pile path.
fn places(plan: &Plan) -> BTreeMap<String, String> {
    plan.items.iter().map(|i| (i.from.clone(), i.to.clone())).collect()
}

fn text_of<'a>(plan: &'a Plan, from: &str) -> Option<&'a str> {
    plan.items.iter().find(|i| i.from == from).unwrap().text.as_deref()
}

/// Every file under `root` with its bytes and modification time.
fn tree(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let meta = std::fs::symlink_metadata(entry.path()).unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                out.insert(entry.path(), (std::fs::read(entry.path()).unwrap(), meta.modified().unwrap()));
            }
        }
    }
    out
}

const DAILY_SAHIL: &[u8] =
    br#"{"format": "MMM DD, YYYY", "folder": "Daily Notes", "template": "Daily Notes/Template"}"#;

/// Sahil's vault, small: `MMM DD, YYYY` in "Daily Notes" with the template beside them, one day
/// written `MMM D, YYYY`, attachments in "Assets", wiki links, and some of everything else.
fn second_brain() -> Fixture {
    vault(&[
        (".obsidian/daily-notes.json", DAILY_SAHIL),
        (".obsidian/app.json", br#"{"attachmentFolderPath": "Assets"}"#),
        (".obsidian/plugins/dataview/data.json", b"{}"),
        (".obsidian.vimrc", b"imap jk <Esc>\n"),
        (".trash/Old idea.md", b"gone\n"),
        (".trash/Older.md", b"gone too\n"),
        (".smart-connections/index.json", b"{}"),
        (
            "Daily Notes/Oct 01, 2024.md",
            b"---\ntags: [daily]\naliases: [Big Day]\n---\nPlanned the week. See [[Work/Plan#Goals|the plan]].\n![[Pasted image 1.png|300]]\nYesterday: [[Sep 30, 2024]]. ^abc\n",
        ),
        ("Daily Notes/Sep 30, 2024.md", b"Quiet day.\n"),
        ("Daily Notes/Nov 6, 2023.md", b"Written the other way.\n"),
        ("Daily Notes/Template.md", b"# {{date}}\n\n## Tasks\n"),
        ("Daily Notes/Week 40.md", b"Not a day.\n"),
        (
            "Work/Plan.md",
            "---\nup: \"[[Oct 01, 2024]]\"\n---\n# Plan\n\
             Started [[Oct 01, 2024]], tasks in [[Daily Notes/Oct 01, 2024#Tasks]], \
             also [[Oct 01, 2024|that day]] and [[Oct 01, 2024#^abc]].\n\
             | when | [[Oct 01, 2024\\|Tuesday]] |\n\
             Markdown: [x](<../Daily Notes/Oct 01, 2024.md>) and [y](../Daily%20Notes/Oct%2001,%202024.md#Tasks).\n\
             ![[Oct 01, 2024]]\n\
             `[[Oct 01, 2024]]` and\n```\n[[Oct 01, 2024]]\n```\n\
             Unchanged: [[Plan]], [[Nowhere]], [web](https://example.org/x).\n\
             %% a note to self %%\n\
             ```dataview\nLIST FROM #daily\n```\n"
                .as_bytes(),
        ),
        ("Work/Ideas.md", b"[[Nov 6, 2023]] was good.\n"),
        ("Literature/Plan.md", b"Another note named Plan.\n"),
        ("Assets/Pasted image 1.png", b"\x89PNG fake"),
        ("Board.canvas", br#"{"nodes":[],"edges":[]}"#),
        ("Drawing.excalidraw.md", b"---\nexcalidraw-plugin: parsed\n---\n## Text Elements\n"),
        ("Books.base", b"views: []\n"),
        ("Latin1.md", b"caf\xe9\n"),
    ])
}

#[test]
fn daily_notes_become_days_and_everything_else_keeps_its_place() {
    let f = second_brain();
    let plan = f.plan();
    let places = places(&plan);
    assert_eq!(places["Daily Notes/Oct 01, 2024.md"], "days/2024-10-01.md");
    assert_eq!(places["Daily Notes/Sep 30, 2024.md"], "days/2024-09-30.md");
    assert_eq!(places["Daily Notes/Nov 6, 2023.md"], "days/2023-11-06.md", "a lookalike, taken");
    assert_eq!(places["Daily Notes/Template.md"], "Daily Notes/Template.md");
    assert_eq!(places["Daily Notes/Week 40.md"], "Daily Notes/Week 40.md");
    assert_eq!(places["Work/Plan.md"], "Work/Plan.md");
    assert_eq!(places["Assets/Pasted image 1.png"], "Assets/Pasted image 1.png");
    assert_eq!(places[".obsidian.vimrc"], ".obsidian.vimrc");
    assert_eq!(places["Board.canvas"], "Board.canvas");
    assert_eq!(places["Latin1.md"], "Latin1.md");
    assert!(!places.keys().any(|p| p.starts_with(".obsidian/") || p.starts_with(".trash")));
    assert_eq!(plan.days, 2);
    assert_eq!(plan.lookalikes.len(), 1);
    assert_eq!(plan.lookalikes[0].format, "MMM D, YYYY");
    assert_eq!(plan.template.as_deref(), Some("Daily Notes/Template.md"));
    assert_eq!(plan.left_files(&Why::Trash), 2);
    assert_eq!(plan.left(&Why::Settings).count(), 1);
    assert_eq!(plan.left(&Why::Hidden).count(), 1);
    assert_eq!(plan.items.iter().find(|i| i.from == "Latin1.md").unwrap().kind, Kind::File);
    assert_eq!(plan.not_utf8, vec!["Latin1.md".to_owned()]);
    assert_eq!(plan.canvases, vec!["Board.canvas".to_owned()]);
    assert_eq!(plan.excalidraw, vec!["Drawing.excalidraw.md".to_owned()]);
    assert_eq!(plan.bases, vec!["Books.base".to_owned()]);
    assert_eq!(plan.comments, (1, 1));
    assert_eq!(plan.dataview, (1, 1));
    assert_eq!(plan.note_embeds, 1);
    assert_eq!(plan.same_names, vec![("Plan".to_owned(), vec!["Work/Plan.md".to_owned(), "Literature/Plan.md".to_owned()])]);
    // A day's frontmatter and text are its own, byte for byte, its own links to days aside.
    let oct1 = text_of(&plan, "Daily Notes/Oct 01, 2024.md").unwrap();
    assert!(oct1.starts_with("---\ntags: [daily]\naliases: [Big Day]\n---\n"));
    assert!(oct1.contains("Yesterday: [[2024-09-30|Sep 30, 2024]]. ^abc"));
    assert!(oct1.contains("[[Work/Plan#Goals|the plan]]"), "links to notes stay");
    assert!(oct1.contains("![[Pasted image 1.png|300]]"));
    assert_eq!(text_of(&plan, "Daily Notes/Sep 30, 2024.md"), None, "copied as it is");
    assert_eq!(text_of(&plan, "Daily Notes/Template.md"), None);
}

#[test]
fn links_to_renamed_days_point_at_the_new_names_and_show_the_same_words() {
    let f = second_brain();
    let plan = f.plan();
    let expected = "---\nup: \"[[Oct 01, 2024]]\"\n---\n# Plan\n\
         Started [[2024-10-01|Oct 01, 2024]], tasks in [[2024-10-01#Tasks|Daily Notes/Oct 01, 2024#Tasks]], \
         also [[2024-10-01|that day]] and [[2024-10-01#^abc|Oct 01, 2024#^abc]].\n\
         | when | [[2024-10-01\\|Tuesday]] |\n\
         Markdown: [x](<../days/2024-10-01.md>) and [y](../days/2024-10-01.md#Tasks).\n\
         ![[2024-10-01]]\n\
         `[[Oct 01, 2024]]` and\n```\n[[Oct 01, 2024]]\n```\n\
         Unchanged: [[Plan]], [[Nowhere]], [web](https://example.org/x).\n\
         %% a note to self %%\n\
         ```dataview\nLIST FROM #daily\n```\n";
    assert_eq!(text_of(&plan, "Work/Plan.md"), Some(expected));
    assert_eq!(
        text_of(&plan, "Work/Ideas.md"),
        Some("[[2023-11-06|Nov 6, 2023]] was good.\n"),
        "links to lookalike days too"
    );
    assert_eq!(plan.frontmatter_links, 1, "properties aren't changed, only counted");
    assert_eq!(plan.links, 10);
    assert_eq!(plan.notes_with_links, 3);
}

#[test]
fn importing_copies_starts_each_history_and_never_writes_the_vault() {
    let f = second_brain();
    let before = tree(&f.vault);
    let plan = f.plan();
    let done = f.apply(&plan);
    assert_eq!(tree(&f.vault), before, "the vault is as it was");
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    assert_eq!((done.days, done.files), (3, 5));
    assert_eq!(f.read("days/2024-09-30.md"), "Quiet day.\n");
    assert_eq!(
        std::fs::read(f.pile.join("Assets/Pasted image 1.png")).unwrap(),
        b"\x89PNG fake"
    );
    assert_eq!(std::fs::read(f.pile.join("Latin1.md")).unwrap(), b"caf\xe9\n");
    assert_eq!(f.read("Work/Plan.md"), text_of(&plan, "Work/Plan.md").unwrap());
    assert!(!f.pile.join("Daily Notes/Oct 01, 2024.md").exists());
    assert!(!f.pile.join(".trash").exists() && !f.pile.join(".obsidian").exists());
    // Every note has a history that starts with it as imported: opened in pile, nothing in it
    // is pile's writing yet, and writing in it saves on top.
    let pile = PileDir::new(&f.pile, WRITER);
    let now = "2026-10-31T11:00:00[Europe/Berlin]".parse().unwrap();
    assert_eq!(done.histories, done.days + done.notes);
    let day = pile.day_page(date(2024, 10, 1));
    let (mut doc, _) = Doc::open(day.clone(), &pile, &now).unwrap();
    let imported = text_of(&plan, "Daily Notes/Oct 01, 2024.md").unwrap();
    assert_eq!(doc.ages_job().run().latest(0..10), None, "as it was imported");
    let edited = format!("{imported}Evening: a walk.\n");
    doc.update(&edited, pile_core::log::Src::Key, &now, &now).unwrap();
    doc.close(&now).unwrap();
    assert_eq!(f.read("days/2024-10-01.md"), edited);
    // The report note.
    let report = done.report.unwrap();
    assert_eq!(report, f.pile.join("notes/Imported from Obsidian 2026-10-31.md"));
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("# Imported from Obsidian"));
    assert!(text.contains("Board.canvas (Canvas)"));
    assert!(text.contains("Latin1.md isn't UTF-8"));
    assert!(text.contains("pile has no day template yet"));
}

#[test]
fn importing_again_brings_only_whats_new() {
    let f = second_brain();
    f.apply(&f.plan());
    let again = f.plan();
    assert!(again.items.is_empty(), "{:?}", places(&again));
    assert!(again.left(&Why::AlreadyThere).count() > 10);
    std::fs::write(f.vault.join("Daily Notes/Oct 02, 2024.md"), "New.\n").unwrap();
    let again = f.plan();
    assert_eq!(places(&again).into_iter().collect::<Vec<_>>(), vec![(
        "Daily Notes/Oct 02, 2024.md".to_owned(),
        "days/2024-10-02.md".to_owned()
    )]);
}

#[test]
fn a_day_the_pile_has_already_is_never_written_over() {
    let f = second_brain();
    std::fs::create_dir_all(f.pile.join("days")).unwrap();
    std::fs::write(f.pile.join("days/2024-10-01.md"), "Written in pile.\n").unwrap();
    let plan = f.plan();
    assert_eq!(places(&plan)["Daily Notes/Oct 01, 2024.md"], "days/2024-10-01.obsidian.md");
    assert!(plan.moved.iter().any(|m| m.pile_had_day));
    assert!(
        text_of(&plan, "Work/Plan.md").unwrap().contains("Started [[2024-10-01.obsidian|Oct 01, 2024]]"),
        "links follow the note to where it went"
    );
    f.apply(&plan);
    assert_eq!(f.read("days/2024-10-01.md"), "Written in pile.\n");
    // And again: its copy is already there.
    let again = f.plan();
    assert!(again.items.is_empty(), "{:?}", places(&again));
}

#[test]
fn two_notes_for_one_date_the_second_goes_beside_it() {
    let f = vault(&[
        (".obsidian/daily-notes.json", DAILY_SAHIL),
        ("Daily Notes/Oct 01, 2024.md", b"One.\n"),
        ("Daily Notes/Oct 1, 2024.md", b"The other.\n"),
        ("Note.md", b"[[Oct 1, 2024]]\n"),
    ]);
    let plan = f.plan();
    let places = places(&plan);
    assert_eq!(places["Daily Notes/Oct 01, 2024.md"], "days/2024-10-01.md", "the configured one wins");
    assert_eq!(places["Daily Notes/Oct 1, 2024.md"], "days/2024-10-01.Oct 1, 2024.md");
    assert_eq!(text_of(&plan, "Note.md"), Some("[[2024-10-01.Oct 1, 2024|Oct 1, 2024]]\n"));
    assert_eq!(plan.moved.len(), 1);
}

#[test]
fn lookalike_days_can_stay_notes() {
    let f = second_brain();
    let plan = f.plan_with(&Options {
        lookalike_days: false,
        ..Options::default()
    });
    assert_eq!(places(&plan)["Daily Notes/Nov 6, 2023.md"], "Daily Notes/Nov 6, 2023.md");
    assert_eq!(text_of(&plan, "Work/Ideas.md"), None);
    assert!(report::text(&plan).contains("written differently: Nov 6, 2023. It stays a note."));
}

#[test]
fn folders_can_be_left_out() {
    let f = second_brain();
    let plan = f.plan_with(&Options {
        leave_out: ["Literature".to_owned()].into(),
        ..Options::default()
    });
    assert!(!places(&plan).contains_key("Literature/Plan.md"));
    assert_eq!(plan.left_files(&Why::LeftOut), 1);
    assert!(plan.same_names.is_empty());
    assert!(plan.folders.iter().any(|(f, _)| f == "Literature"), "still offered");
}

#[test]
fn nested_formats_and_periodic_notes() {
    let f = vault(&[
        // Periodic Notes wins over the core plugin's (stale) settings.
        (".obsidian/daily-notes.json", br#"{"format": "MMM DD, YYYY", "folder": "Old"}"#),
        (".obsidian/community-plugins.json", br#"["periodic-notes"]"#),
        (
            ".obsidian/plugins/periodic-notes/data.json",
            br#"{"daily": {"enabled": true, "folder": "Journal/", "format": "YYYY/MM/YYYY-MM-DD", "template": "Templates/Day.md"}, "weekly": {"enabled": true, "format": "gggg-[W]ww"}}"#,
        ),
        (".obsidian/templates.json", br#"{"folder": "Templates"}"#),
        ("Journal/2024/10/2024-10-01.md", b"First.\n"),
        ("Journal/2024/10/2024-10-02.md", b"[[2024-10-01]] and [[Journal/2024/10/2024-10-01|yesterday]]\n"),
        ("Journal/2024/2024-W40.md", b"A week.\n"),
        ("Templates/Day.md", b"<% tp.date.now() %>\n"),
        ("Templates/Meeting.md", b"<% tp.file.title %>\n"),
    ]);
    let plan = f.plan();
    let places = places(&plan);
    assert_eq!(places["Journal/2024/10/2024-10-01.md"], "days/2024-10-01.md");
    assert_eq!(places["Journal/2024/10/2024-10-02.md"], "days/2024-10-02.md");
    assert_eq!(places["Journal/2024/2024-W40.md"], "Journal/2024/2024-W40.md");
    assert_eq!(plan.template.as_deref(), Some("Templates/Day.md"));
    assert_eq!((plan.templates, plan.templater), (2, 2));
    // `[[2024-10-01]]` already names the day; the path one is pointed at it.
    assert_eq!(
        text_of(&plan, "Journal/2024/10/2024-10-02.md"),
        Some("[[2024-10-01]] and [[2024-10-01|yesterday]]\n")
    );
    f.apply(&plan);
    assert!(!f.pile.join("Journal/2024/10").exists(), "emptied folders aren't made");
    assert!(f.pile.join("Journal/2024/2024-W40.md").exists());
}

#[test]
fn a_vault_without_daily_notes_settings_offers_strict_dates() {
    let f = vault(&[
        (".obsidian/app.json", b"{}"),
        ("2024-01-05.md", b"A day.\n"),
        ("Inbox/2024-01-06.md", b"Another.\n"),
        ("Inbox/2024-1-7.md", b"Not strict.\n"),
        ("Ideas.md", b"[[2024-01-06]]\n"),
    ]);
    let plan = f.plan();
    let places = places(&plan);
    assert_eq!(places["2024-01-05.md"], "days/2024-01-05.md");
    assert_eq!(places["Inbox/2024-01-06.md"], "days/2024-01-06.md");
    assert_eq!(places["Inbox/2024-1-7.md"], "Inbox/2024-1-7.md");
    assert_eq!(text_of(&plan, "Ideas.md"), None, "already the day's name");
    assert!(report::text(&plan).contains("2 notes named like days"));

    let none = vault(&[("Ideas.md", b"Thoughts.\n"), ("Work/Plan.md", b"Plans.\n")]);
    let plan = none.plan();
    assert_eq!(plan.day_items(), 0);
    assert!(report::text(&plan).contains("No daily notes found."));
}

#[test]
fn attachments_beside_notes_show_and_name_clashes_are_listed() {
    let f = vault(&[
        (".obsidian/daily-notes.json", br#"{"folder": "Daily"}"#),
        (".obsidian/app.json", br#"{"attachmentFolderPath": "./attachments"}"#),
        ("Daily/2024-10-01.md", b"![[image.png]] ![[photo.jpg|200x100]] ![](attachments/chart.png)\n"),
        ("Daily/attachments/image.png", b"day image"),
        ("Daily/attachments/photo.jpg", b"photo"),
        ("Daily/attachments/chart.png", b"chart"),
        ("Work/attachments/image.png", b"work image"),
    ]);
    let plan = f.plan();
    assert_eq!(plan.settings.attachments, pile_import::settings::Attachments::BesideNoteIn("attachments".into()));
    let places = places(&plan);
    assert_eq!(places["Daily/attachments/image.png"], "Daily/attachments/image.png", "in place");
    // From days/, image.png is found by a name two files have; photo and chart by theirs.
    assert_eq!(plan.by_name.len(), 1, "{:?}", plan.by_name);
    assert!(plan.by_name[0].contains("image.png"));
    assert_eq!(text_of(&plan, "Daily/2024-10-01.md"), None, "pictures' links aren't changed");
}

#[test]
fn attachments_at_the_root_and_in_their_own_folder_need_nothing() {
    for (setting, at) in [(&br#"{"attachmentFolderPath": "/"}"#[..], "a.png"), (br#"{"attachmentFolderPath": "Files/"}"#, "Files/a.png")] {
        let f = vault(&[
            (".obsidian/daily-notes.json", br#"{"folder": "Daily"}"#),
            (".obsidian/app.json", setting),
            ("Daily/2024-10-01.md", format!("![[a.png]] ![]({at})\n").as_bytes()),
            (at, b"png"),
        ]);
        let plan = f.plan();
        assert!(plan.by_name.is_empty(), "{:?}", plan.by_name);
        assert_eq!(places(&plan)[at], at);
    }
}

#[test]
fn a_config_folder_of_its_own_name_is_read_and_left_behind() {
    let f = vault(&[
        (".obsidian-work/daily-notes.json", br#"{"format": "DD.MM.YYYY", "folder": "Tage"}"#),
        ("Tage/01.10.2024.md", b"Erster.\n"),
    ]);
    let plan = f.plan();
    assert_eq!(places(&plan)["Tage/01.10.2024.md"], "days/2024-10-01.md");
    assert_eq!(plan.left(&Why::Settings).next().unwrap().path, ".obsidian-work");
}

#[test]
fn symlinks_and_files_not_downloaded_are_listed_not_followed() {
    let f = vault(&[("Note.md", b"x\n"), ("Folder/.Big.pdf.icloud", b"stub")]);
    std::os::unix::fs::symlink("/tmp", f.vault.join("Elsewhere")).unwrap();
    let plan = f.plan();
    assert_eq!(plan.left(&Why::Symlink).next().unwrap().path, "Elsewhere");
    assert_eq!(plan.left(&Why::NotDownloaded).next().unwrap().path, "Folder/Big.pdf");
    assert_eq!(places(&plan).len(), 1);
}

#[test]
fn the_summary_reads_plainly() {
    let f = second_brain();
    let text = report::text(&f.plan());
    for line in [
        "Second Brain · 9 notes, 5 other files",
        "- 2 days. Your daily notes in “Daily Notes”, named like “Oct 01, 2024”, become pile days.",
        "- 1 more looks like a day, written differently: Nov 6, 2023. It becomes a day too.",
        "- “Daily Notes/Template” is your daily-note template. pile has no day template yet, so it comes in as a note.",
        "- 10 links to your daily notes will point at the new day names. What they show doesn't change.",
        "- Shown as plain text in pile: 1 comment (%% %%) in 1 note, which Obsidian hides; 1 Dataview block (the query, not its table); 1 embed of other notes; 1 Canvas; 1 Excalidraw drawing; 1 Base.",
        "- Not brought: Obsidian's settings and plugins; 2 files in its trash; 1 hidden folder or file (named with a leading dot, which Obsidian doesn't show either).",
        "Your vault isn't changed.",
    ] {
        assert!(text.contains(line), "missing {line:?} in\n{text}");
    }
}

#[test]
fn a_pile_inside_the_vault_or_around_it_is_refused() {
    let f = vault(&[("Note.md", b"x\n")]);
    let inside = plan(&f.vault, &f.vault.join("Pile"), &Options::default());
    assert_eq!(inside.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    let around = plan(&f.vault, f.vault.parent().unwrap(), &Options::default());
    assert_eq!(around.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    assert!(!f.vault.join("Pile").exists());
}

/// Readwise names its clippings after whole sentences: one in Sahil's vault is 251 bytes. It
/// comes in like any other note.
#[test]
fn a_note_named_near_the_limit_comes_in() {
    let name = format!("Literature/{}.md", "A very long title ".repeat(14).trim_end());
    assert!(name.len() - "Literature/".len() > 240);
    let f = vault(&[(name.as_str(), b"Quote.\n"), ("Short.md", b"x\n")]);
    let plan = f.plan();
    let done = f.apply(&plan);
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    assert_eq!(f.read(&name), "Quote.\n");
    assert!(!report::text(&plan).contains("too long"));
}
