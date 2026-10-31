//! What an import says: the summary shown before it (`summary`), plain and short, and the report
//! note it leaves in the pile (`note`), with every file that needs a look
//! (`docs/research/import-obsidian.md` §7.1, §7.2).

use std::collections::BTreeMap;

use jiff::Zoned;

use crate::apply::Done;
use crate::plan::{Kind, Plan, Why};
use crate::settings::DailySource;

/// A line of the summary: a few words that lead (`612 days.`), then the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub lead: String,
    pub rest: String,
}

fn line(lead: impl Into<String>, rest: impl Into<String>) -> Line {
    Line {
        lead: lead.into(),
        rest: rest.into(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", group(n), if n == 1 { one } else { many })
}

pub fn plural_days(n: usize) -> String {
    plural(n, "day", "days")
}

pub fn plural_notes(n: usize) -> String {
    plural(n, "note", "notes")
}

pub fn plural_files(n: usize) -> String {
    plural(n, "file", "files")
}

pub fn plural_other_files(n: usize) -> String {
    plural(n, "other file", "other files")
}

pub fn plural_links(n: usize) -> String {
    plural(n, "link", "links")
}

/// 1559 → "1,559".
pub fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{} MB", (b as f64 / 1e6).round()),
        b if b >= 1_000 => format!("{} KB", (b as f64 / 1e3).round()),
        b => format!("{b} bytes"),
    }
}

/// "a · b · c", the first few, then how many more.
fn some(names: &[String], few: usize) -> String {
    let mut out = names.iter().take(few).cloned().collect::<Vec<_>>().join(" · ");
    if names.len() > few {
        out.push_str(&format!(" and {} more", group(names.len() - few)));
    }
    out
}

fn stem(rel: &str) -> String {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    file.strip_suffix(".md").unwrap_or(file).to_owned()
}

/// The title: "Second Brain · 1,559 notes, 102 other files (93 MB)".
pub fn title(plan: &Plan) -> String {
    format!(
        "{} · {}, {} ({})",
        plan.name,
        plural(plan.notes() + plan.day_items(), "note", "notes"),
        plural(plan.other_files(), "other file", "other files"),
        size(plan.bytes())
    )
}

/// The summary, before anything is copied.
pub fn summary(plan: &Plan) -> Vec<Line> {
    let mut out = Vec::new();
    let days = plan.items.iter().filter(|i| matches!(i.kind, Kind::Day(_)));
    match &plan.settings.daily {
        Some(daily) => {
            let place = if daily.folder.is_empty() {
                "at the top of your vault".to_owned()
            } else {
                format!("in “{}”", daily.folder)
            };
            let from = match daily.source {
                DailySource::PeriodicNotes => " (from Periodic Notes)",
                DailySource::DailyNotes => "",
            };
            if let Some(problem) = &plan.format_problem {
                out.push(line(
                    "Daily notes not read.",
                    format!("Their name format{from} can't be read: {problem}."),
                ));
            } else if plan.days > 0 {
                let latest = days.clone().filter_map(|i| match i.kind {
                    Kind::Day(d) => Some(d),
                    _ => None,
                });
                let example = match (latest.max(), daily.format()) {
                    (Some(d), Ok(f)) => f.write(d),
                    _ => daily.format.clone(),
                };
                out.push(line(
                    format!("{}.", plural(plan.days, "day", "days")),
                    format!(
                        "Your daily notes{from} {place}, named like “{example}”, become pile days."
                    ),
                ));
            } else {
                out.push(line(
                    "No daily notes found",
                    format!("{place} named like “{}”. Your days in pile start today.", daily.format),
                ));
            }
        }
        None if plan.lookalikes.is_empty() => out.push(line(
            "No daily notes found.",
            "Everything comes in as notes; your days in pile start today.",
        )),
        None => {}
    }
    if !plan.lookalikes.is_empty() {
        let names: Vec<String> = plan.lookalikes.iter().map(|l| stem(&l.from)).collect();
        let (lead, rest) = if plan.settings.daily.is_some() {
            (
                if names.len() == 1 {
                    "1 more looks like a day,".to_owned()
                } else {
                    format!("{} more look like days,", group(names.len()))
                },
                format!("written differently: {}.", some(&names, 3)),
            )
        } else {
            (
                format!("{} named like days", plural(names.len(), "note", "notes")),
                format!("(YYYY-MM-DD): {}.", some(&names, 3)),
            )
        };
        let then = match (plan.options.lookalike_days, names.len()) {
            (true, 1) => " It becomes a day too.",
            (true, _) => " They become days too.",
            (false, 1) => " It stays a note.",
            (false, _) => " They stay notes.",
        };
        out.push(line(lead, format!("{rest}{then}")));
    }
    if !plan.ambiguous.is_empty() {
        let names: Vec<String> = plan.ambiguous.iter().map(|r| stem(r)).collect();
        out.push(line(
            format!("{} could be two different dates,", plural(names.len(), "note", "notes")),
            format!("so they stay notes: {}.", some(&names, 3)),
        ));
    }
    let beside_pile: Vec<&_> = plan.moved.iter().filter(|m| m.pile_had_day).collect();
    if !beside_pile.is_empty() {
        out.push(line(
            format!("{} already in this pile.", plural(beside_pile.len(), "day is", "days are")),
            "Nothing there is changed; the vault's note goes beside it, as “<day>.obsidian”.",
        ));
    }
    let two = plan.moved.len() - beside_pile.len();
    if two > 0 {
        out.push(line(
            format!("{} for a date that has one already;", plural(two, "note", "notes")),
            "each goes beside its day, as a note of that day.",
        ));
    }
    if let Some(template) = &plan.template {
        out.push(line(
            format!("“{}”", stem_path(template)),
            "is your daily-note template. pile has no day template yet, so it comes in as a note.",
        ));
    }
    let mut by_folder: BTreeMap<&str, usize> = BTreeMap::new();
    for item in plan.items.iter().filter(|i| i.kind == Kind::Note) {
        let top = item.from.split_once('/').map_or("", |(t, _)| t);
        *by_folder.entry(top).or_default() += 1;
    }
    let mut folders: Vec<(&str, usize)> = by_folder.into_iter().filter(|(f, _)| !f.is_empty()).collect();
    folders.sort_by_key(|(f, n)| (std::cmp::Reverse(*n), *f));
    let folder_list: Vec<String> = folders.iter().map(|(f, n)| format!("{f} ({})", group(*n))).collect();
    if plan.notes() > 0 {
        let rest = if folder_list.is_empty() {
            "keep their places.".to_owned()
        } else {
            format!("keep their folders: {}.", some(&folder_list, 4))
        };
        out.push(line(
            format!("{} other {}", group(plan.notes()), if plan.notes() == 1 { "note" } else { "notes" }),
            rest,
        ));
    }
    if plan.links > 0 {
        out.push(line(
            plural(plan.links, "link", "links"),
            "to your daily notes will point at the new day names. What they show doesn't change.",
        ));
    }
    if plan.frontmatter_links > 0 {
        out.push(line(
            format!("{} in properties", plural(plan.frontmatter_links, "day link", "day links")),
            format!(
                "{} left as written, since pile never changes a note's properties.",
                if plan.frontmatter_links == 1 { "is" } else { "are" }
            ),
        ));
    }
    let mut text = Vec::new();
    if plan.comments.0 > 0 {
        text.push(format!(
            "{} (%% %%) in {}, which Obsidian hides",
            plural(plan.comments.0, "comment", "comments"),
            plural(plan.comments.1, "note", "notes")
        ));
    }
    if plan.dataview.0 > 0 {
        text.push(format!(
            "{} (the query, not its table)",
            plural(plan.dataview.0, "Dataview block", "Dataview blocks")
        ));
    }
    if plan.note_embeds > 0 {
        text.push(format!(
            "{} of other notes",
            plural(plan.note_embeds, "embed", "embeds")
        ));
    }
    if !plan.canvases.is_empty() {
        text.push(plural(plan.canvases.len(), "Canvas", "Canvases"));
    }
    if !plan.excalidraw.is_empty() {
        text.push(plural(plan.excalidraw.len(), "Excalidraw drawing", "Excalidraw drawings"));
    }
    if !plan.bases.is_empty() {
        text.push(plural(plan.bases.len(), "Base", "Bases"));
    }
    if !text.is_empty() {
        out.push(line("Shown as plain text in pile:", format!("{}.", text.join("; "))));
    }
    let mut not = vec!["Obsidian's settings and plugins".to_owned()];
    let trash = plan.left_files(&Why::Trash);
    if trash > 0 {
        not.push(format!("{} in its trash", plural(trash, "file", "files")));
    }
    let hidden = plan.left(&Why::Hidden).count() + plan.left(&Why::Git).count();
    if hidden > 0 {
        not.push(format!(
            "{} (named with a leading dot, which Obsidian doesn't show either)",
            plural(hidden, "hidden folder or file", "hidden folders and files")
        ));
    }
    let links = plan.left(&Why::Symlink).count();
    if links > 0 {
        not.push(plural(links, "link to another folder", "links to other folders"));
    }
    let left_out: Vec<String> = plan.left(&Why::LeftOut).map(|l| format!("{} ({})", l.path, group(l.files))).collect();
    if !left_out.is_empty() {
        not.push(format!("the folders you left out: {}", left_out.join(", ")));
    }
    out.push(line("Not brought:", format!("{}.", not.join("; "))));
    let evicted = plan.left(&Why::NotDownloaded).count();
    if evicted > 0 {
        out.push(line(
            format!("{} in iCloud", plural(evicted, "file is", "files are")),
            "but not on this Mac, so they're left out. Download them in Finder and import again to bring them.",
        ));
    }
    let there = plan.left(&Why::AlreadyThere).count();
    if there > 0 {
        out.push(line(
            format!("{} already in this pile", plural(there, "file is", "files are")),
            "as they are in the vault, so they're skipped.",
        ));
    }
    let other = plan.left(&Why::PileHasOther).count() + plan.left(&Why::DayHasName).count();
    if other > 0 {
        out.push(line(
            format!("{} the pile already has a file named", plural(other, "file", "files")),
            "the same, with something else in it. The pile's is kept; they're listed in the report.",
        ));
    }
    let mut look = Vec::new();
    if !plan.same_names.is_empty() {
        look.push(format!("{} that more than one note has", plural(plan.same_names.len(), "name", "names")));
    }
    if !plan.by_name.is_empty() {
        look.push(format!(
            "{} in days that pile finds by a name two files share",
            plural(plan.by_name.len(), "link or picture", "links or pictures")
        ));
    }
    if !plan.not_utf8.is_empty() {
        look.push(format!("{} that isn't UTF-8", plural(plan.not_utf8.len(), "note", "notes")));
    }
    if !look.is_empty() {
        out.push(line("To look at afterwards:", format!("{}. The report lists them.", look.join("; "))));
    }
    if plan.other_files() > 0 {
        out.push(line(
            "Pictures and other files",
            "come along, and sync to your other devices with the notes.",
        ));
    }
    out.push(line(
        "If sync is on,",
        "these notes and files go to your bucket, encrypted, and can't be removed from it later.",
    ));
    out
}

fn stem_path(rel: &str) -> &str {
    rel.strip_suffix(".md").unwrap_or(rel)
}

/// The summary as plain text, for the command line.
pub fn text(plan: &Plan) -> String {
    let mut out = format!("{}\n\n", title(plan));
    for l in summary(plan) {
        out.push_str(&format!("- {} {}\n", l.lead, l.rest));
    }
    out.push_str("\nYour vault isn't changed.\n");
    out
}

/// The report note, Markdown: where it came from, what came in where, and what needs a look.
pub fn note(plan: &Plan, done: &Done, now: &Zoned) -> String {
    let mut out = String::new();
    let at = now.strftime("%Y-%m-%d %H:%M");
    out.push_str(&format!("# Imported from Obsidian\n\n“{}”, from `{}`, on {at}. The vault wasn't changed.\n\n", plan.name, plan.vault.display()));
    out.push_str(&format!(
        "Brought in: {}, {}, {}.\n\n",
        plural(done.days, "day", "days"),
        plural(done.notes, "note", "notes"),
        plural(done.files, "other file", "other files")
    ));
    out.push_str("## Before importing\n\n");
    for l in summary(plan) {
        out.push_str(&format!("- **{}** {}\n", l.lead, l.rest));
    }
    out.push('\n');
    let section = |out: &mut String, title: &str, lines: Vec<String>| {
        if lines.is_empty() {
            return;
        }
        out.push_str(&format!("## {title}\n\n"));
        for l in lines {
            out.push_str(&format!("- {l}\n"));
        }
        out.push('\n');
    };
    section(
        &mut out,
        "Couldn't be done",
        done.problems.clone(),
    );
    let mut look = Vec::new();
    for (name, paths) in &plan.same_names {
        look.push(format!("“{name}” is the name of {}: {}. A link by that name opens one of them.", plural(paths.len(), "note", "notes"), paths.join(", ")));
    }
    for l in &plan.by_name {
        look.push(format!("{l} (found by name; another file has it too)"));
    }
    for p in &plan.not_utf8 {
        look.push(format!("{p} isn't UTF-8 text: copied, but pile can't open it as a note."));
    }
    for l in plan.left(&Why::PileHasOther) {
        look.push(format!("{}: the pile has a different file there; the pile's was kept.", l.path));
    }
    for l in plan.left(&Why::DayHasName) {
        look.push(format!("{}: a day page from your daily notes has this name; not copied.", l.path));
    }
    for l in plan.left(&Why::NotDownloaded) {
        look.push(format!("{}: in iCloud, not downloaded to this Mac; not copied.", l.path));
    }
    for l in plan.left.iter() {
        if let Why::Unreadable(e) = &l.why {
            look.push(format!("{}: couldn't be read ({e}); not copied.", l.path));
        }
    }
    for l in plan.left(&Why::Symlink) {
        look.push(format!("{}: a link to another folder; not followed.", l.path));
    }
    section(&mut out, "Needs a look", look);
    section(
        &mut out,
        "Days that went beside their day",
        plan.moved.iter().map(|m| format!("{} → {}", m.from, m.to)).collect(),
    );
    section(
        &mut out,
        "Kept as text",
        plan.canvases
            .iter()
            .map(|c| format!("{c} (Canvas)"))
            .chain(plan.excalidraw.iter().map(|c| format!("{c} (Excalidraw)")))
            .chain(plan.bases.iter().map(|c| format!("{c} (Base)")))
            .collect(),
    );
    section(
        &mut out,
        "Links changed",
        plan.items
            .iter()
            .filter(|i| i.links > 0)
            .map(|i| format!("{}: {}", i.to, plural(i.links, "link", "links")))
            .collect(),
    );
    section(
        &mut out,
        "Days",
        plan.items
            .iter()
            .filter(|i| matches!(i.kind, Kind::Day(_)))
            .map(|i| format!("{} → {}", i.from, i.to))
            .collect(),
    );
    out
}
