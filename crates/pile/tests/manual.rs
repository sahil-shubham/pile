//! pile's manual (`pile::manual`), made from the app: it has every command in the menu bar with
//! its keys and what it does, every key `.pile/settings.json` takes and every command `pile` runs;
//! every section of it reads as Markdown in pile's own parser; Help → pile Manual shows it in a
//! window of its own, read-only; and `pile manual --out` writes it out for the website.

use std::process::Command;

use gpui_kit::{Action, AnyWindowHandle, AppContext as _, OwnedMenuItem, TestAppContext};
use pile::manual::{self, Manual};
use pile_markdown::Text;
use pile_markdown::decoration::InlineDecorations;
use pile_markdown::reveal::Reveal;
use pile_markdown::syntax::{BlockKind, Syntax};

/// pile as the binary starts it, menu bar and all, and its manual.
fn launch(cx: &mut TestAppContext) -> Manual {
    cx.update(pile::init);
    cx.update(pile::set_menus);
    cx.update(|cx| manual::build(cx))
}

fn section<'a>(manual: &'a Manual, id: &str) -> &'a str {
    &manual
        .sections
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no {id} section"))
        .markdown
}

/// What's under the `## heading` in `markdown`, up to the next one.
fn under<'a>(markdown: &'a str, heading: &str) -> &'a str {
    let start = markdown
        .find(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("no ## {heading}"))
        + 1;
    let rest = &markdown[start..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 4);
    &rest[..end]
}

/// The cells of the table row in `markdown` whose first cell is `first`.
fn row(markdown: &str, first: &str) -> Option<Vec<String>> {
    markdown.lines().find_map(|line| {
        let cells = cells(line)?;
        (cells.first().map(String::as_str) == Some(first)).then_some(cells)
    })
}

/// A table row's cells, trimmed, split where a `|` isn't escaped.
fn cells(line: &str) -> Option<Vec<String>> {
    let inner = line.strip_prefix("| ")?.strip_suffix(" |")?;
    let mut cells = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cells.last_mut()?.push_str("\\|");
                chars.next();
            }
            '|' => cells.push(String::new()),
            c => cells.last_mut()?.push(c),
        }
    }
    Some(cells.into_iter().map(|c| c.trim().to_owned()).collect())
}

/// Every command in the menu bar as the app set it: the menus it's in and its name.
fn menu_bar(cx: &mut TestAppContext) -> Vec<(Vec<String>, String, Box<dyn Action>)> {
    fn walk(
        items: &[OwnedMenuItem],
        menus: &[String],
        out: &mut Vec<(Vec<String>, String, Box<dyn Action>)>,
    ) {
        for item in items {
            match item {
                OwnedMenuItem::Action { name, action, .. } => {
                    out.push((menus.to_vec(), name.clone(), action.boxed_clone()))
                }
                OwnedMenuItem::Submenu(menu) => {
                    let mut inside = menus.to_vec();
                    inside.push(menu.name.to_string());
                    walk(&menu.items, &inside, out);
                }
                _ => {}
            }
        }
    }
    let bar = cx.update(|cx| cx.get_menus()).expect("a menu bar");
    let mut commands = Vec::new();
    for menu in &bar {
        walk(&menu.items, &[menu.name.to_string()], &mut commands);
    }
    commands
}

#[gpui_kit::test]
fn every_menu_command_is_in_the_manual_with_its_keys(cx: &mut TestAppContext) {
    let manual = launch(cx);
    let menus = section(&manual, "menus");
    let commands = menu_bar(cx);
    assert!(commands.len() > 40, "{} commands", commands.len());
    for (path, name, _) in &commands {
        // In its menu's table, under the submenu that holds it: "Find → Find Next" under Edit.
        let shown: Vec<&str> = path[1..].iter().map(String::as_str).chain([name.as_str()]).collect();
        let shown = shown.join(" → ");
        let cells = row(under(menus, &path[0]), &shown)
            .unwrap_or_else(|| panic!("{} → {shown} isn't in the manual", path[0]));
        assert!(!cells[2].is_empty(), "the manual doesn't say what {shown} does");
    }
    // Their keys, as the keymap has them.
    assert_eq!(row(under(menus, "Go"), "Open a File…").unwrap()[1], "`⌘P`");
    assert_eq!(row(under(menus, "Edit"), "Find → Find Next").unwrap()[1], "`⌘G`");
    assert_eq!(row(under(menus, "View"), "Bigger").unwrap()[1], "`⌘=`, `⌘+`");
    assert_eq!(row(under(menus, "Help"), "pile Manual").unwrap()[1], "");
    // Nothing is described that the menu bar doesn't have.
    for (described, _) in manual::MENU_HELP {
        assert!(
            commands.iter().any(|(path, name, _)| {
                format!("{} → {name}", path.join(" → ")) == *described
            }),
            "{described} is in the manual but not in the menu bar"
        );
    }
}

#[gpui_kit::test]
fn the_page_s_keys_are_the_ones_it_answers_to(cx: &mut TestAppContext) {
    let manual = launch(cx);
    let keys = section(&manual, "keys");
    assert_eq!(row(under(keys, "Formatting"), "Bold").unwrap()[1], "`⌘B`");
    assert_eq!(row(under(keys, "Formatting"), "Code").unwrap()[1], "`` ⌃` ``");
    assert_eq!(row(under(keys, "Tables"), "Insert a table").unwrap()[1], "`⌥⌘T`");
    assert_eq!(row(under(keys, "Writing"), "Check or uncheck a task").unwrap()[1], "`⌃X`");
    // A key a menu command takes in the page is the command's, not the editor's: ⌘0 is Actual
    // Size, so Paragraph has none and isn't listed; ⌘L asks about the selection.
    assert!(row(keys, "Paragraph").is_none());
    assert!(row(keys, "Heading one level up").is_none());
    // ⌘↩ sends a thread note, and adds a table row anywhere else.
    assert_eq!(row(under(keys, "Tables"), "Add a row below").unwrap()[1], "`⌘↩`");
    assert_eq!(row(under(keys, "Thread notes"), "Send the note").unwrap()[1], "`⌘↩`");
    // Vim's, from its own tables.
    let vim = section(&manual, "vim");
    assert_eq!(row(under(vim, "Space, the leader"), "Open a file").unwrap()[1], "`Space Space`");
    assert!(under(vim, "What pile's Vim doesn't have").contains("- Macros: `q`, `@`"));
}

#[gpui_kit::test]
fn every_setting_is_in_the_manual(cx: &mut TestAppContext) {
    let manual = launch(cx);
    let settings = section(&manual, "settings");
    let keys = manual::settings_keys();
    // Every key `Settings` writes on its own is among them; the rest are written once set.
    fn leaves(path: String, value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    let inner = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                    leaves(inner, value, out);
                }
            }
            _ => out.push(path),
        }
    }
    let mut written = Vec::new();
    let defaults = serde_json::to_value(pile::settings::Settings::default()).unwrap();
    leaves(String::new(), &defaults, &mut written);
    for path in &written {
        assert!(keys.iter().any(|k| k.path == *path), "{path} isn't in the manual");
    }
    for key in &keys {
        let cells = row(settings, &format!("`{}`", key.path))
            .unwrap_or_else(|| panic!("{} isn't in the manual", key.path));
        assert!(!cells[3].is_empty(), "the manual doesn't say what {} is for", key.path);
    }
    for (described, _) in manual::SETTINGS_HELP {
        assert!(
            keys.iter().any(|k| k.path == *described),
            "{described} is in the manual but isn't a setting"
        );
    }
    let text_size = row(settings, "`editor.text_size`").unwrap();
    assert_eq!(text_size[1..3], ["a number", "`16`"]);
    let folder = row(settings, "`backup.folder`").unwrap();
    assert_eq!(folder[1..3], ["text", "not set"]);
}

/// The commands `main` runs before it takes its argument as a path: the strings its first `match`
/// on the argument tests for, up to the arm that does nothing.
fn dispatched(main: &str) -> Vec<&str> {
    let start = main
        .find("match args.first()")
        .expect("main matches its first argument");
    let arms = &main[start..];
    let end = arms.find("_ => {}").expect("an arm that does nothing");
    arms[..end]
        .lines()
        .filter(|line| line.trim_start().starts_with("Some("))
        .flat_map(|line| line.split('"').skip(1).step_by(2))
        .collect()
}

#[gpui_kit::test]
fn every_command_main_runs_is_in_the_manual(cx: &mut TestAppContext) {
    let manual = launch(cx);
    let cli = section(&manual, "cli");
    let commands = dispatched(include_str!("../src/main.rs"));
    assert!(commands.contains(&"history") && commands.contains(&"manual"), "{commands:?}");
    for command in &commands {
        assert!(
            cli.contains(&format!("\n## pile {command}\n")),
            "pile {command} isn't in the manual"
        );
    }
    for command in manual::COMMANDS {
        assert!(
            commands.contains(&command.name),
            "pile {} is in the manual but main doesn't run it",
            command.name
        );
        assert!(cli.contains(command.usage), "pile {}'s usage", command.name);
    }
}

/// `text` parsed by pile's editor: no parser fault, blocks that cover it, and each block's
/// decorations as the page draws them.
fn reads(text: &str) -> Syntax {
    let doc = Text::from(text);
    let syntax = Syntax::parse(&doc);
    assert!(syntax.fault().is_none(), "the parser faulted: {:?}\n{text}", syntax.fault());
    assert_eq!(syntax.len(), doc.len(), "the blocks cover the text");
    for (start, block) in syntax.blocks() {
        InlineDecorations::for_block(&doc, start, block, &Reveal::default());
    }
    syntax
}

#[test]
fn every_hand_written_section_reads_as_markdown() {
    for text in manual::PROSE {
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"), "{text}");
        reads(text);
    }
}

#[gpui_kit::test]
fn the_reference_reads_as_markdown_tables(cx: &mut TestAppContext) {
    let manual = launch(cx);
    for section in &manual.sections {
        let syntax = reads(&section.markdown);
        let tables = syntax.blocks().filter(|(_, b)| b.kind() == BlockKind::Table).count();
        if ["menus", "keys", "settings", "vim"].contains(&section.id) {
            assert!(tables > 0, "{} has no table", section.id);
        }
    }
    let menus = manual.sections.iter().find(|s| s.id == "menus").unwrap();
    let tables = reads(&menus.markdown)
        .blocks()
        .filter(|(_, b)| b.kind() == BlockKind::Table)
        .count();
    assert_eq!(tables, menu_bar(cx).iter().map(|(p, _, _)| p[0].clone()).collect::<std::collections::BTreeSet<_>>().len());
    let sections: Vec<&manual::Section> = manual.sections.iter().collect();
    reads(&manual::document(&sections).0);
}

fn menu_action(cx: &mut TestAppContext, menu: &str, item: &str) -> Box<dyn Action> {
    menu_bar(cx)
        .into_iter()
        .find(|(path, name, _)| path == &[menu.to_owned()] && name == item)
        .map(|(_, _, action)| action)
        .unwrap_or_else(|| panic!("no {item} in {menu}"))
}

fn manual_window(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, gpui_kit::Entity<manual::ManualView>)> {
    cx.update(|cx| manual::window(cx))
}

#[gpui_kit::test]
fn help_pile_manual_shows_it_read_only(cx: &mut TestAppContext) {
    launch(cx);
    let show = menu_action(cx, "Help", "pile Manual");
    cx.update(|cx| cx.dispatch_action(show.as_ref()));
    cx.run_until_parked();
    let (window, view) = manual_window(cx).expect("the manual is open");
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let text = cx.update(|cx| view.read(cx).text(cx));
    assert!(text.starts_with("# Today's page and notes\n\nOpen pile and today's page is there"));
    assert!(text.contains("\n# Menus\n\n"));
    // The list beside it goes to each section's heading.
    let contents = cx.update(|cx| view.read(cx).contents().to_vec());
    assert_eq!(contents.len(), 14);
    for (_, title, at) in &contents {
        assert!(text[*at..].starts_with(&format!("# {title}\n")), "{title}");
    }
    cx.update(|cx| view.update(cx, |view, cx| view.show_section("cli", cx)));
    cx.run_until_parked();

    // Read-only: typing changes nothing.
    cx.simulate_input(window, "typed");
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| view.read(cx).text(cx)), text);

    // Choosing it again brings the same window forward; Esc closes it.
    cx.update(|cx| cx.dispatch_action(show.as_ref()));
    cx.run_until_parked();
    assert_eq!(manual_window(cx).map(|(w, _)| w), Some(window));
    cx.simulate_keystrokes(window, "escape");
    cx.run_until_parked();
    assert!(manual_window(cx).is_none());
}

#[gpui_kit::test]
fn help_keyboard_shortcuts_brings_its_open_window_forward(cx: &mut TestAppContext) {
    launch(cx);
    let show = menu_action(cx, "Help", "Keyboard Shortcuts");
    cx.update(|cx| cx.dispatch_action(show.as_ref()));
    cx.run_until_parked();
    let (window, _) = cx
        .update(|cx| pile::shortcuts::window(cx))
        .expect("Keyboard Shortcuts is open");
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows().len());
    // Chosen again with it in front: that window, and no second one.
    cx.update(|cx| cx.dispatch_action(show.as_ref()));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| pile::shortcuts::window(cx)).map(|(w, _)| w),
        Some(window)
    );
    assert_eq!(cx.update(|cx| cx.windows().len()), windows);
}

fn pile(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pile"))
        .args(args)
        .output()
        .expect("pile runs")
}

#[test]
fn pile_manual_writes_a_file_a_section_and_an_index() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("manual");
    let run = pile(&["manual", "--out", out.to_str().unwrap()]);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let index: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(out.join("index.json")).unwrap()).unwrap();
    let ids: Vec<&str> = index.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "today", "files", "saving", "editor", "finding", "sync", "sharing", "agent", "vim",
            "menus", "keys", "settings", "cli", "limits"
        ]
    );
    for entry in &index {
        let file = entry["file"].as_str().unwrap();
        assert_eq!(file, format!("{}.md", entry["id"].as_str().unwrap()));
        assert!(!entry["title"].as_str().unwrap().is_empty());
        let text = std::fs::read_to_string(out.join(file)).unwrap();
        assert!(!text.trim().is_empty() && !text.starts_with("# "), "{file}: the title is the index's");
    }
    // Its keys are the keymap's, as the app makes it.
    let menus = std::fs::read_to_string(out.join("menus.md")).unwrap();
    assert!(menus.contains("| Open a File… | `⌘P` |"), "{menus}");

    let one = pile(&["manual", "--section", "saving"]);
    assert!(one.status.success());
    let text = String::from_utf8(one.stdout).unwrap();
    assert!(text.starts_with("# Saving and history\n\nThere's no Save command"), "{text}");
    assert!(!text.contains("\n# "), "one section");

    assert_eq!(pile(&["manual", "--section", "nothing"]).status.code(), Some(2));
    assert_eq!(pile(&["manual", "--outt", "x"]).status.code(), Some(2));
}
