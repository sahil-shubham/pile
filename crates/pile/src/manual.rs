//! Help → pile Manual: what pile does and how, made by pile itself, so it says what this build
//! does. Its prose is written by hand (`manual/*.md`, built in); its reference sections are made
//! from what the app runs on: the menu bar and the keymap (`shortcuts`), Vim's own tables, the
//! settings pile keeps (`settings::Settings`) and each command's own usage text. One manual, read
//! three ways: Help → pile Manual shows it in a window of its own, read-only, in the page's styles
//! (`window`); `pile manual` prints it, or writes it out for the website, a Markdown file a section
//! and `index.json`; and the agent's `manual` tool reads it (`for_agent`). The tests in
//! `tests/manual.rs` fail when a menu command, a setting or a command is missing from it.

mod window;

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Keymap};
use serde_json::Value;

use crate::shortcuts::{self, Row};

pub use window::{CONTEXT, CloseManual, ManualView, ShowManual, init, open, window};

/// The manual, its sections in order.
pub struct Manual {
    pub sections: Vec<Section>,
}

/// A section: its id (its file on the website is `<id>.md`), its title, and its text in Markdown
/// without the title, its own headings from `##` down.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub markdown: String,
}

const TODAY: &str = include_str!("manual/today.md");
const FILES: &str = include_str!("manual/files.md");
const SAVING: &str = include_str!("manual/saving.md");
const EDITOR: &str = include_str!("manual/editor.md");
const FINDING: &str = include_str!("manual/finding.md");
const SYNC: &str = include_str!("manual/sync.md");
const SHARING: &str = include_str!("manual/sharing.md");
const AGENT: &str = include_str!("manual/agent.md");
const VIM: &str = include_str!("manual/vim.md");
const SETTINGS: &str = include_str!("manual/settings.md");
const CLI: &str = include_str!("manual/cli.md");
const LIMITS: &str = include_str!("manual/limits.md");

/// Everything written by hand, in the manual's order: whole sections, and what comes before the
/// reference in Vim keys, Settings and The command line.
pub const PROSE: [&str; 12] = [
    TODAY, FILES, SAVING, EDITOR, FINDING, SYNC, SHARING, AGENT, VIM, SETTINGS, CLI, LIMITS,
];

/// The manual as this build of pile has it, its keys read from the keymap as it is now, and Vim's
/// from the writer's own config.
pub fn build(cx: &App) -> Manual {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let section = |id, title, markdown: String| Section {
        id,
        title,
        markdown,
    };
    Manual {
        sections: vec![
            section("today", "Today's page and notes", TODAY.to_owned()),
            section("files", "Where your files are", FILES.to_owned()),
            section("saving", "Saving and history", SAVING.to_owned()),
            section("editor", "Writing and what renders", EDITOR.to_owned()),
            section("finding", "Finding things", FINDING.to_owned()),
            section("sync", "Sync and backup", SYNC.to_owned()),
            section("sharing", "Sharing a page", SHARING.to_owned()),
            section("agent", "The agent", AGENT.to_owned()),
            section(
                "vim",
                "Vim keys",
                format!("{VIM}{}", vim_reference(&crate::vim_config::config(cx))),
            ),
            section("menus", "Menus", menus_reference(&keymap)),
            section("keys", "Keys", keys_reference(&keymap)),
            section(
                "settings",
                "Settings",
                format!("{SETTINGS}\n{}", settings_reference()),
            ),
            section("cli", "The command line", format!("{CLI}{}", cli_reference())),
            section("limits", "What pile doesn't do yet", LIMITS.to_owned()),
        ],
    }
}

/// The manual for the agent's `manual` tool.
pub fn for_agent(cx: &App) -> Arc<pile_agent::tools::Manual> {
    let sections = build(cx)
        .sections
        .into_iter()
        .map(|section| pile_agent::tools::ManualSection {
            id: section.id.to_owned(),
            title: section.title.to_owned(),
            markdown: section.markdown,
        })
        .collect();
    Arc::new(pile_agent::tools::Manual { sections })
}

/// `sections` as one Markdown document, each under its title as a `#` heading, and where each
/// heading starts in it.
pub fn document(sections: &[&Section]) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(sections.len());
    for (i, section) in sections.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        starts.push(text.len());
        let _ = write!(text, "# {}\n\n{}", section.title, section.markdown);
    }
    (text, starts)
}

// ---- The reference, from the app --------------------------------------------------------------

/// What each menu command does, by its place in the menu bar. A test fails when a command in the
/// menu bar has no line here, or a line here has no command.
pub const MENU_HELP: &[(&str, &str)] = &[
    #[cfg(target_os = "macos")]
    ("pile → About pile", "This pile's version and the build it was made from."),
    #[cfg(target_os = "macos")]
    ("pile → Check for Updates…", "Looks for a newer pile now, and says what it found. Once one has downloaded, Restart to Update appears under it."),
    ("pile → Settings…", "Sync and backup, the agent, what you've shared, Vim keys, where your pile is and updates."),
    ("pile → Vim Keys", "Vim's keys in the page, in every window; ticked while they're on."),
    ("pile → Backup Folder…", "Chooses the folder snapshots of your pile go to."),
    ("pile → Back Up Now", "Takes a snapshot now, once a backup folder is chosen."),
    ("pile → Quit pile", "Quits. There's nothing to save first."),
    ("File → New Note", "Asks for a name and makes the note in `notes/`, or opens the note that has it."),
    ("File → Open…", "Opens a file or folder from anywhere."),
    ("File → Rename…", "Renames the note shown; its history goes with it."),
    ("File → Share…", "Makes the page shown into a web page, or updates or unshares it."),
    ("File → Import from Obsidian…", "Copies an Obsidian vault into a pile, without changing the vault."),
    ("File → Move to Trash", "Puts the page shown in the Trash, and goes back to the page before."),
    ("File → Close Window", "Closes the window."),
    ("Edit → Undo", "Takes back the last change."),
    ("Edit → Redo", "Does again what Undo took back."),
    ("Edit → Cut", "Moves the selection to the clipboard."),
    ("Edit → Copy", "Copies the selection."),
    ("Edit → Paste", "Pastes; a web address pasted over a selection makes it a link."),
    ("Edit → Select All", "Selects the whole page."),
    ("Edit → Find → Find…", "Finds in the page."),
    ("Edit → Find → Find and Replace…", "Finds and replaces in the page."),
    ("Edit → Find → Find Next", "Goes to the next match."),
    ("Edit → Find → Find Previous", "Goes to the match before."),
    ("Edit → Find → Use Selection for Find", "Makes the selected text what Find Next finds."),
    ("Edit → Highlight → Yellow", "Highlights the selection in yellow, or makes the highlight the caret is in yellow."),
    ("Edit → Highlight → Green", "The same, in green."),
    ("Edit → Highlight → Blue", "The same, in blue."),
    ("Edit → Highlight → Pink", "The same, in pink."),
    ("Edit → Highlight → Purple", "The same, in purple."),
    ("Edit → Highlight → Remove Highlight", "Takes away the highlight the selection or the caret is in."),
    ("Edit → Open Link", "Follows the link at the caret, in this window."),
    ("Edit → Open Link in New Window", "Follows the link at the caret, in a new window."),
    ("Go → Open a File…", "Finds a file in the window's folder by its name."),
    ("Go → Search Text…", "Searches the text of every file in the window's folder."),
    ("Go → Today", "Today's page."),
    ("Go → Back", "What the window showed before."),
    ("Go → Forward", "Forward again, after Back."),
    ("Go → Previous Day", "The day before this one that has a page."),
    ("Go → Next Day", "The day after this one that has a page."),
    ("Go → Page History…", "Every moment of the page shown: see the page as it was then, and put it back."),
    ("Go → Ask About Selection", "Starts a thread with the agent about the selection or the caret's line, or opens the thread already there."),
    ("View → Sidebar", "Shows or hides the sidebar."),
    ("View → Files", "The sidebar's files."),
    ("View → Outline", "The sidebar's outline of the page, by its headings."),
    ("View → Threads", "The sidebar's list of the page's threads."),
    ("View → Bigger", "Makes the page's text bigger, in every window."),
    ("View → Smaller", "Makes the page's text smaller."),
    ("View → Actual Size", "Puts the page's text back to 16 points."),
    ("View → Source Mode", "Shows every page as styled source, every mark in view."),
    ("View → Focus Mode", "Fades everything but the block the caret is in."),
    ("View → Typewriter Mode", "Keeps the caret's line in the middle of the window."),
    ("View → Line Numbers", "Numbers the lines of code blocks."),
    ("View → Image Previews → In Page", "Shows each image under the line that holds it."),
    ("View → Image Previews → Under the Caret's Line", "Shows only the caret line's image, and the others as text."),
    ("View → Private Mode", "Shows every word on screen made up, for showing pile to someone."),
    ("Help → pile Manual", "This manual."),
    ("Help → Keyboard Shortcuts", "Every key pile answers to, in a window of its own."),
    ("Help → Send Feedback…", "Writes an email to Sahil from your own mail app, with a screenshot and diagnostics if you tick them."),
];

/// A menu command's place in the menu bar: `Edit → Find → Find Next`.
pub fn menu_path(command: &shortcuts::MenuCommand) -> String {
    let mut path: Vec<&str> = command.menus.iter().map(|m| m.as_ref()).collect();
    path.push(&command.name);
    path.join(" → ")
}

/// Every command in the menu bar, menu by menu, with its keys and what it does.
fn menus_reference(keymap: &Keymap) -> String {
    let mut out = String::from(
        "Every command in the menu bar, with its keys. Help → Keyboard Shortcuts lists the same \
         keys, and the keys that work in the page, which the Keys section lists too.\n",
    );
    let mut menu: Option<gpui_kit::SharedString> = None;
    for command in shortcuts::menu_commands() {
        if menu.as_ref() != Some(&command.menus[0]) {
            let _ = write!(
                out,
                "\n## {}\n\n| Command | Keys | What it does |\n|---|---|---|\n",
                command.menus[0]
            );
            menu = Some(command.menus[0].clone());
        }
        let path = menu_path(&command);
        let name = path.split_once(" → ").map_or(path.as_str(), |(_, name)| name);
        let what = MENU_HELP
            .iter()
            .find(|(p, _)| *p == path)
            .map_or("", |(_, what)| what);
        let keys = shortcuts::keys_for(keymap, command.action.as_ref());
        let _ = writeln!(out, "| {} | {} | {} |", cell(name), keys_cell(&keys), cell(what));
    }
    out
}

/// The keys of the page and of pile's other places.
fn keys_reference(keymap: &Keymap) -> String {
    let mut out = String::from(
        "The keys that work in the page and in pile's other places, besides the menus' (see \
         Menus). In the page the Mac's own text keys work as in any Mac app: ⌥← and ⌥→ go a word \
         at a time, ⌘← and ⌘→ (and Home and End) to the line's ends, ⌘↑ and ⌘↓ to the page's, ⌃A \
         and ⌃E to the paragraph's, ⌃K cuts to the paragraph's end and ⌃Y puts it back, and ⇧ \
         with a key that moves selects as it goes.\n",
    );
    for section in shortcuts::place_sections(keymap) {
        table(&mut out, &section.title, &section.rows);
    }
    out
}

/// Vim's commands by kind, its leader's keys, and what it refuses.
fn vim_reference(config: &pile_vim::config::Config) -> String {
    let mut out = String::new();
    for section in shortcuts::vim_sections(config) {
        table(&mut out, &section.title, &section.rows);
    }
    out.push_str(
        "\n## What pile's Vim doesn't have\n\nThese are refused by name, and their keys do \
         nothing.\n\n",
    );
    let mut refused: Vec<(&str, Vec<String>)> = Vec::new();
    for missing in pile_vim::MISSING {
        let keys = code(&shortcuts::vim_keys(missing.keys));
        match refused.iter_mut().find(|(what, _)| *what == missing.what) {
            Some((_, all)) => all.push(keys),
            None => refused.push((missing.what, vec![keys])),
        }
    }
    for (name, _, what) in pile_vim::MISSING_EX {
        let keys = code(&format!(":{name}"));
        match refused.iter_mut().find(|(w, _)| w == what) {
            Some((_, all)) => all.push(keys),
            None => refused.push((*what, vec![keys])),
        }
    }
    for (what, keys) in refused {
        let _ = writeln!(out, "- {}: {}", capitalised(what), keys.join(", "));
    }
    out
}

/// What each key in `.pile/settings.json` is for, by its path, in the order the manual lists them.
/// A test fails when `Settings` writes a key that has no line here, or a line here has no key.
pub const SETTINGS_HELP: &[(&str, &str)] = &[
    ("editor.vim", "Vim keys in the page (pile → Vim Keys)."),
    ("editor.text_size", "The page's text size in points, 12 to 28 (View → Bigger, Smaller, Actual Size)."),
    ("editor.line_numbers", "Numbers beside the lines of code blocks (View → Line Numbers)."),
    ("editor.focus", "Focus mode (View → Focus Mode)."),
    ("editor.typewriter", "Typewriter mode (View → Typewriter Mode)."),
    ("editor.image_previews", "Where images show (View → Image Previews): `\"in_page\"`, each under its line, or `\"under_caret_line\"`, only the caret line's."),
    ("agent.base_url", "Where the agent's questions go: OpenRouter, as Settings → Agent sets it, or a model server of your own, such as `http://localhost:11434/v1`. Without `agent`, the agent isn't set up."),
    ("agent.model", "The model the agent asks, as its server names it."),
    ("backup.folder", "The folder snapshots go to (pile → Backup Folder…). Without `backup`, pile takes none."),
    ("update.check", "Whether pile looks for a newer version once a day while it's in front (Settings → Updates)."),
    ("editor.welcomed", "pile's own: whether anything has been written in this pile, after which the welcome page never comes back."),
    ("editor.hint_keys_used", "pile's own: the keys the empty day's hint names that you've used; the hint goes once each has been."),
    ("editor.focus_explained", "pile's own: whether focus mode has said what it does, the first time it was on."),
    ("editor.typewriter_explained", "pile's own: the same, for typewriter mode."),
    ("editor.private_explained", "pile's own: the same, for private mode."),
    ("editor.line_age_explained", "pile's own: whether the line's age (\"You, just now\") has said what it is."),
];

/// A key in `.pile/settings.json`: its path (`editor.vim`), the kind of value it takes, and its
/// value when nothing has set it (`None`: absent until something does).
pub struct SettingKey {
    pub path: String,
    pub kind: &'static str,
    pub default: Option<String>,
}

/// Every key pile writes in `.pile/settings.json`, from `Settings` itself: one with every part
/// set, so the keys left out while they're empty are found too. In `SETTINGS_HELP`'s order, then
/// any key it doesn't have. A field added to `Settings` stops this compiling until it's set here
/// as well.
pub fn settings_keys() -> Vec<SettingKey> {
    use crate::settings::{AgentSettings, BackupSettings, EditorSettings, Settings, UpdateSettings};
    let every = Settings {
        editor: EditorSettings {
            hint_keys_used: vec![String::new()],
            ..EditorSettings::default()
        },
        agent: Some(AgentSettings {
            base_url: String::new(),
            model: String::new(),
        }),
        backup: Some(BackupSettings {
            folder: PathBuf::new(),
        }),
        update: UpdateSettings::default(),
    };
    let every = serde_json::to_value(every).expect("settings serialize");
    let defaults = serde_json::to_value(Settings::default()).expect("settings serialize");
    let mut found = Vec::new();
    leaves(String::new(), &every, &mut found);
    found.sort_by_key(|(path, _)| {
        SETTINGS_HELP
            .iter()
            .position(|(p, _)| p == path)
            .unwrap_or(usize::MAX)
    });
    found
        .into_iter()
        .map(|(path, value)| {
            let kind = match value {
                Value::Bool(_) => "true or false",
                Value::Number(_) => "a number",
                Value::String(_) => "text",
                Value::Array(_) => "a list",
                _ => "a value",
            };
            let default = defaults
                .pointer(&format!("/{}", path.replace('.', "/")))
                .map(json_text);
            SettingKey {
                path,
                kind,
                default,
            }
        })
        .collect()
}

/// Every value in `value` that isn't an object, by its dotted path.
fn leaves(path: String, value: &Value, found: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let inner = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                leaves(inner, value, found);
            }
        }
        value => found.push((path, value.clone())),
    }
}

/// A value as `.pile/settings.json` holds it, a whole number without its `.0`.
fn json_text(value: &Value) -> String {
    match value.as_f64() {
        Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", n as i64),
        _ => value.to_string(),
    }
}

/// Every key in `.pile/settings.json`, as a table.
fn settings_reference() -> String {
    let mut out = String::from(
        "| Key | Value | Default | What it's for |\n|---|---|---|---|\n",
    );
    for key in settings_keys() {
        let what = SETTINGS_HELP
            .iter()
            .find(|(p, _)| *p == key.path)
            .map_or("", |(_, what)| what);
        let default = key.default.as_deref().map_or("not set".to_owned(), code);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            cell(&code(&key.path)),
            key.kind,
            cell(&default),
            cell(what)
        );
    }
    out
}

/// A `pile` command: what it's for, and its usage, the text the command prints itself.
pub struct Command {
    pub name: &'static str,
    pub what: &'static str,
    pub usage: &'static str,
}

/// Every command `pile` takes besides a path. A test fails when `main` runs a command that isn't
/// here, or one here that it doesn't run.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "history",
        what: "A page's history from its edit log: every change (the default), or the page as it was at a time (`--at`) or after a change (`--seq`).",
        usage: crate::history::USAGE,
    },
    Command {
        name: "snapshots",
        what: "Lists the snapshots in the backup folder, or in another with `--from`.",
        usage: crate::snapshots_cli::SNAPSHOTS,
    },
    Command {
        name: "backup",
        what: "Takes a snapshot now, into the backup folder or `--to` another.",
        usage: crate::snapshots_cli::BACKUP,
    },
    Command {
        name: "restore",
        what: "Restores a snapshot into a new folder, checking every file against its hash. `--from` reads another backup folder, for a pile that's gone.",
        usage: crate::snapshots_cli::RESTORE,
    },
    Command {
        name: "check",
        what: "A fingerprint of the pile that writes nothing in it, or a list of the bucket it syncs with, and how two of them differ: for telling that a move, a restore or a sync left your pile whole.",
        usage: crate::check::USAGE,
    },
    Command {
        name: "sync",
        what: "Settings' sync, from a terminal.",
        usage: crate::sync::USAGE,
    },
    Command {
        name: "import",
        what: "Copies an Obsidian vault into a pile, as File → Import from Obsidian… does.",
        usage: crate::import_flow::USAGE,
    },
    Command {
        name: "perf",
        what: "How long pile took to open, and what it costs while it runs, from this Mac's own record of it.",
        usage: "usage: pile perf",
    },
    Command {
        name: "manual",
        what: "This manual, as Markdown.",
        usage: USAGE,
    },
];

/// Every command, its usage as it prints it.
fn cli_reference() -> String {
    let mut out = String::new();
    for command in COMMANDS {
        let _ = write!(
            out,
            "\n## pile {}\n\n{}\n\n```text\n{}\n```\n",
            command.name, command.what, command.usage
        );
    }
    out
}

/// A table of `rows` under `title`, each what it does and its keys.
fn table(out: &mut String, title: &str, rows: &[Row]) {
    let _ = write!(out, "\n## {title}\n\n| What | Keys |\n|---|---|\n");
    for row in rows {
        let _ = writeln!(out, "| {} | {} |", cell(&row.what), keys_cell(&row.keys));
    }
}

/// Keys as a table cell: each as code, apart.
fn keys_cell(keys: &[String]) -> String {
    let keys: Vec<String> = keys.iter().map(|key| cell(&code(key))).collect();
    keys.join(", ")
}

/// `text` as inline code that shows it as it is: fenced by one backtick more than its longest
/// run of them, with a space inside each fence when it starts or ends with one.
fn code(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// `text` in a table cell, its `|` escaped, as a table needs even inside code.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

// ---- `pile manual` ----------------------------------------------------------------------------

pub const USAGE: &str = "usage: pile manual [--out DIR] [--section ID]\n\
Prints pile's manual as Markdown. --out writes it to DIR instead, a file a section (ID.md) and \
index.json, which lists each section's id, title and file, in order. --section prints or writes \
that section alone.";

/// `pile manual …`. Exits 2 on a usage error, 1 if the manual can't be written.
pub fn cli(args: &[String]) -> i32 {
    let mut out: Option<PathBuf> = None;
    let mut only: Option<String> = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--out", Some(dir)) if out.is_none() => out = Some(dir.into()),
            ("--section", Some(id)) if only.is_none() => only = Some(id.clone()),
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }
    // The manual's keys are the keymap's, which `crate::init` makes in an app: one with no window,
    // no menu bar and no Dock icon, that ends here.
    gpui_kit::platform::headless().run(move |cx| {
        crate::init(cx);
        let manual = build(cx);
        std::process::exit(emit(&manual, out.as_deref(), only.as_deref()));
    });
    1
}

/// Prints `manual`, or writes it to `out`; only the section `only`, if given.
fn emit(manual: &Manual, out: Option<&Path>, only: Option<&str>) -> i32 {
    let sections: Vec<&Section> = match only {
        None => manual.sections.iter().collect(),
        Some(id) => match manual.sections.iter().find(|s| s.id == id) {
            Some(section) => vec![section],
            None => {
                let ids: Vec<&str> = manual.sections.iter().map(|s| s.id).collect();
                eprintln!(
                    "pile manual: there's no section {id}; the sections are {}",
                    ids.join(", ")
                );
                return 2;
            }
        },
    };
    let done = match out {
        Some(dir) => write_out(dir, &sections).map(|()| {
            eprintln!(
                "pile manual: {} sections and index.json in {}",
                sections.len(),
                dir.display()
            )
        }),
        None => io::stdout().lock().write_all(document(&sections).0.as_bytes()),
    };
    match done {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("pile manual: {error}");
            1
        }
    }
}

/// Writes `sections` to `dir`, a Markdown file each (`<id>.md`), and `index.json`: each one's id,
/// title and file, in order.
pub fn write_out(dir: &Path, sections: &[&Section]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut index = Vec::with_capacity(sections.len());
    for section in sections {
        let file = format!("{}.md", section.id);
        std::fs::write(dir.join(&file), &section.markdown)?;
        index.push(serde_json::json!({
            "id": section.id,
            "title": section.title,
            "file": file,
        }));
    }
    let mut json = serde_json::to_vec_pretty(&index)?;
    json.push(b'\n');
    std::fs::write(dir.join("index.json"), json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_shows_any_key_as_it_is() {
        assert_eq!(code("⌘B"), "`⌘B`");
        assert_eq!(code("`"), "`` ` ``");
        assert_eq!(code("⌃`"), "`` ⌃` ``");
        assert_eq!(code("a``b"), "```a``b```");
        assert_eq!(cell(&code("|")), "`\\|`");
    }

    #[test]
    fn a_document_puts_each_section_under_its_title() {
        let one = Section {
            id: "one",
            title: "One",
            markdown: "First.\n".into(),
        };
        let two = Section {
            id: "two",
            title: "Two",
            markdown: "Second.\n".into(),
        };
        let (text, starts) = document(&[&one, &two]);
        assert_eq!(text, "# One\n\nFirst.\n\n# Two\n\nSecond.\n");
        assert_eq!(starts, [0, 15]);
        assert!(text[starts[1]..].starts_with("# Two"));
    }

    #[test]
    fn written_out_a_section_is_a_file_and_a_line_in_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("manual");
        let saving = Section {
            id: "saving",
            title: "Saving and history",
            markdown: "There's no Save command.\n".into(),
        };
        write_out(&out, &[&saving]).unwrap();
        assert_eq!(
            std::fs::read_to_string(out.join("saving.md")).unwrap(),
            "There's no Save command.\n"
        );
        let index: Value =
            serde_json::from_slice(&std::fs::read(out.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index,
            serde_json::json!([{"id": "saving", "title": "Saving and history", "file": "saving.md"}])
        );
    }

    #[test]
    fn whole_numbers_are_written_without_a_point() {
        assert_eq!(json_text(&serde_json::json!(16.0)), "16");
        assert_eq!(json_text(&serde_json::json!(16.5)), "16.5");
        assert_eq!(json_text(&serde_json::json!("in_page")), "\"in_page\"");
        assert_eq!(json_text(&serde_json::json!(false)), "false");
    }
}
