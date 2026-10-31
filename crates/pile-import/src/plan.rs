//! What importing a vault would do, worked out by reading it (and the pile, to never write over
//! anything there), writing nothing: `plan`. `crate::apply` then does it.
//!
//! The vault's files keep their folders at the pile's root, byte for byte; its daily notes become
//! pile days, `days/YYYY-MM-DD.md`; the one change made inside a note is to links that lead to a
//! day whose name changed, and those keep the words they show (`docs/research/import-obsidian.md`
//! §4.4).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use jiff::civil::Date;

use crate::moment::Format;
use crate::scan::{self, Found, Link, Zone};
use crate::settings::Settings;

/// Choices the person importing makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Top-level folders not brought in.
    pub leave_out: BTreeSet<String>,
    /// Notes in the daily folder whose names read as dates in a nearby format (`Nov 6, 2023`
    /// beside `Nov 06, 2023`), made days too.
    pub lookalike_days: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            leave_out: BTreeSet::new(),
            lookalike_days: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A daily note, now this day's page (or a stem beside it).
    Day(Date),
    /// Any other Markdown note.
    Note,
    /// Anything else: pictures, PDFs, canvases, and Markdown that isn't UTF-8.
    File,
}

/// A file the import brings in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its path in the vault, `/` between folders.
    pub from: String,
    /// Its path in the pile.
    pub to: String,
    pub kind: Kind,
    /// The note's text with its links to renamed days changed; `None` when it's copied as it is.
    pub text: Option<String>,
    /// How many of its links were changed.
    pub links: usize,
    pub size: u64,
}

/// Why something in the vault isn't brought in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Obsidian's settings and plugins (`.obsidian/`).
    Settings,
    /// In Obsidian's trash (`.trash/`).
    Trash,
    /// git's (`.git/`, `.gitignore`).
    Git,
    /// Another hidden file or folder (a plugin's own, `.smart-connections/`).
    Hidden,
    /// A link to somewhere else on the disk.
    Symlink,
    /// In iCloud, not downloaded to this Mac.
    NotDownloaded,
    /// Couldn't be read.
    Unreadable(String),
    /// A folder chosen to be left out.
    LeftOut,
    /// Already in the pile, the same bytes (an earlier import).
    AlreadyThere,
    /// The pile has a different file at that path; the pile's is kept.
    PileHasOther,
    /// One of the vault's daily notes became a day page with that name.
    DayHasName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub path: String,
    pub why: Why,
    /// Files inside, for a folder.
    pub files: usize,
}

/// A note in the daily folder named like a day in another format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookalike {
    pub from: String,
    pub date: Date,
    pub format: String,
}

/// A note that couldn't go to `days/<date>.md`, and where it went instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// Because the pile already has that day (else: another note is that day).
    pub pile_had_day: bool,
}

/// The plan, and everything the summary and the report say.
#[derive(Clone, Debug)]
pub struct Plan {
    pub vault: PathBuf,
    /// The vault's name: its folder's.
    pub name: String,
    pub pile: PathBuf,
    pub options: Options,
    pub settings: Settings,
    /// Why the daily-note format couldn't be used, if it couldn't.
    pub format_problem: Option<String>,
    /// What's brought in, in the order it's copied.
    pub items: Vec<Item>,
    pub left: Vec<Left>,
    /// Daily notes in the configured format.
    pub days: usize,
    /// Notes that look like days in a nearby format (made days when `options.lookalike_days`).
    pub lookalikes: Vec<Lookalike>,
    /// Names two formats read as different dates, kept as notes.
    pub ambiguous: Vec<String>,
    /// The daily-note template, when the vault has it.
    pub template: Option<String>,
    /// Notes in the Templates folder.
    pub templates: usize,
    /// Daily notes that went beside their day instead (two for one date, or the pile had it).
    pub moved: Vec<Moved>,
    /// Links to renamed days changed, in how many notes.
    pub links: usize,
    pub notes_with_links: usize,
    /// Links to days in frontmatter, left as written.
    pub frontmatter_links: usize,
    pub comments: (usize, usize),
    pub dataview: (usize, usize),
    pub templater: usize,
    pub note_embeds: usize,
    pub canvases: Vec<String>,
    pub bases: Vec<String>,
    pub excalidraw: Vec<String>,
    pub not_utf8: Vec<String>,
    /// Note names with more than one note: a link by name may lead to either.
    pub same_names: Vec<(String, Vec<String>)>,
    /// Links and pictures in moved days that pile finds by a name two files have.
    pub by_name: Vec<String>,
    /// Top-level folders, and how many files each has.
    pub folders: Vec<(String, usize)>,
}

impl Plan {
    pub fn notes(&self) -> usize {
        self.items.iter().filter(|i| i.kind == Kind::Note).count()
    }

    pub fn day_items(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.kind, Kind::Day(_))).count()
    }

    pub fn other_files(&self) -> usize {
        self.items.iter().filter(|i| i.kind == Kind::File).count()
    }

    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }

    pub fn left(&self, why: &Why) -> impl Iterator<Item = &Left> {
        self.left.iter().filter(move |l| &l.why == why)
    }

    pub fn left_files(&self, why: &Why) -> usize {
        self.left(why).map(|l| l.files).sum()
    }
}

/// `path` with symlinks resolved, as far as it exists.
fn resolved(path: &Path) -> PathBuf {
    match (path.canonicalize(), path.parent(), path.file_name()) {
        (Ok(p), _, _) => p,
        (Err(_), Some(parent), Some(name)) if !parent.as_os_str().is_empty() => resolved(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// Reads the vault at `vault` and works out importing it into the pile at `pile` (which needn't
/// exist yet). Writes nothing.
pub fn plan(vault: &Path, pile: &Path, options: &Options) -> std::io::Result<Plan> {
    if !vault.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} isn't a folder", vault.display()),
        ));
    }
    let (v, p) = (resolved(vault), resolved(pile));
    if p.starts_with(&v) || v.starts_with(&p) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            if p.starts_with(&v) {
                "the pile would be inside the vault; choose a pile outside it"
            } else {
                "the vault is inside the pile; move it out first, or choose another pile"
            },
        ));
    }
    let settings = Settings::read(vault);
    let name = vault
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "vault".into());
    let mut left = Vec::new();
    let mut files: Vec<(String, u64)> = Vec::new();
    walk(vault, "", settings.config.as_deref(), &mut files, &mut left);

    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    for (rel, _) in &files {
        if let Some((top, _)) = rel.split_once('/') {
            *folders.entry(top.to_owned()).or_default() += 1;
        }
    }
    // Folders left out.
    let mut kept = Vec::new();
    let mut left_out: BTreeMap<String, usize> = BTreeMap::new();
    for (rel, size) in files {
        match rel.split_once('/') {
            Some((top, _)) if options.leave_out.contains(top) => {
                *left_out.entry(top.to_owned()).or_default() += 1;
            }
            _ => kept.push((rel, size)),
        }
    }
    for (folder, n) in left_out {
        left.push(Left {
            path: folder,
            why: Why::LeftOut,
            files: n,
        });
    }
    let files = kept;

    // Text of every Markdown note, read once.
    let mut texts: HashMap<String, String> = HashMap::new();
    let mut not_utf8 = Vec::new();
    for (rel, _) in &files {
        if is_md(rel) {
            match std::fs::read(vault.join(rel)) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(text) => {
                        texts.insert(rel.clone(), text);
                    }
                    Err(_) => not_utf8.push(rel.clone()),
                },
                Err(e) => left.push(Left {
                    path: rel.clone(),
                    why: Why::Unreadable(e.to_string()),
                    files: 1,
                }),
            }
        }
    }
    let files: Vec<(String, u64)> = files
        .into_iter()
        .filter(|(rel, _)| !is_md(rel) || texts.contains_key(rel) || not_utf8.contains(rel))
        .collect();

    // Days.
    let mut format_problem = None;
    let mut template = None;
    let mut templates = 0;
    let mut configured: Vec<(String, Date)> = Vec::new();
    let mut lookalikes: Vec<Lookalike> = Vec::new();
    let mut ambiguous = Vec::new();
    let in_folder = |rel: &str, folder: &str| -> Option<String> {
        let stem = rel.strip_suffix(".md")?;
        if folder.is_empty() {
            Some(stem.to_owned())
        } else {
            stem.strip_prefix(folder)?.strip_prefix('/').map(str::to_owned)
        }
    };
    let presets: Vec<Format> = ["YYYY-MM-DD", "YYYY.MM.DD", "YYYY/MM/DD", "YYYY/MM/YYYY-MM-DD", "YYYY_MM_DD"]
        .iter()
        .map(|f| Format::parse(f).expect("a preset"))
        .collect();
    let in_templates = |rel: &str| {
        settings
            .templates
            .as_deref()
            .is_some_and(|t| rel.starts_with(&format!("{t}/")))
    };
    let mut md: Vec<&String> = texts.keys().collect();
    md.sort();
    for rel in &md {
        if in_templates(rel) {
            templates += 1;
        }
    }
    match &settings.daily {
        Some(daily) => {
            let format = match daily.format() {
                Ok(f) => Some(f),
                Err(e) => {
                    format_problem = Some(e);
                    None
                }
            };
            let mut nearby: Vec<Format> = format.iter().map(Format::loosened).collect();
            nearby.extend(presets.iter().cloned());
            for rel in &md {
                if daily.template.as_deref().is_some_and(|t| rel.strip_suffix(".md") == Some(t)) {
                    template = Some((*rel).clone());
                    continue;
                }
                let Some(name) = in_folder(rel, &daily.folder) else {
                    continue;
                };
                if in_templates(rel) {
                    continue;
                }
                if let Some(date) = format.as_ref().and_then(|f| f.read(&name)) {
                    configured.push(((*rel).clone(), date));
                    continue;
                }
                let read: BTreeMap<Date, &Format> =
                    nearby.iter().rev().filter_map(|f| Some((f.read(&name)?, f))).collect();
                match read.len() {
                    0 => {}
                    1 => {
                        let (date, f) = read.into_iter().next().expect("one");
                        lookalikes.push(Lookalike {
                            from: (*rel).clone(),
                            date,
                            format: f.as_str().to_owned(),
                        });
                    }
                    _ => ambiguous.push((*rel).clone()),
                }
            }
        }
        None => {
            // Nothing configured: notes named strictly `YYYY-MM-DD`, wherever they are.
            for rel in &md {
                let file = rel.rsplit('/').next().unwrap_or(rel);
                if in_templates(rel) {
                    continue;
                }
                if let Some(date) = presets[0].read(file.strip_suffix(".md").unwrap_or(file)) {
                    lookalikes.push(Lookalike {
                        from: (*rel).clone(),
                        date,
                        format: "YYYY-MM-DD".into(),
                    });
                }
            }
        }
    }

    // Where each day goes: the configured name first, then a lookalike; a second note for a date
    // goes beside it as a stem.
    let mut wanted: Vec<(String, Date)> = configured.clone();
    if options.lookalike_days {
        wanted.extend(lookalikes.iter().map(|l| (l.from.clone(), l.date)));
    }
    let mut days_to: BTreeMap<String, String> = BTreeMap::new();
    let mut moved = Vec::new();
    let mut taken: HashSet<String> = HashSet::new();
    for (rel, date) in &wanted {
        let primary = format!("days/{date}.md");
        let to = if taken.insert(primary.to_lowercase()) {
            primary
        } else {
            let stem = rel
                .rsplit('/')
                .next()
                .and_then(|f| f.strip_suffix(".md"))
                .unwrap_or("note");
            // Not checked against the pile: an earlier import's copy is found the same later.
            let to = free(&format!("days/{date}.{stem}"), &taken, None);
            taken.insert(to.to_lowercase());
            moved.push(Moved {
                from: rel.clone(),
                to: to.clone(),
                pile_had_day: false,
            });
            to
        };
        days_to.insert(rel.clone(), to);
    }
    let day_dates: HashMap<&str, Date> = wanted.iter().map(|(r, d)| (r.as_str(), *d)).collect();

    let index = Index::new(&files);
    let mut rewritten = rewrite_all(&texts, &days_to, &index);
    // A day the pile already has, different from this note: the note goes beside it.
    let mut changed = false;
    for (rel, to) in days_to.clone() {
        let bytes = rewritten
            .get(&rel)
            .map(|(t, _, _)| t.as_bytes())
            .unwrap_or_else(|| texts[&rel].as_bytes());
        if let Some(false) = same_as_pile(pile, &to, bytes) {
            let date = day_dates[rel.as_str()];
            // An earlier import's copy of this note keeps its place.
            let earlier = format!("days/{date}.obsidian.md");
            let alt = if same_as_pile(pile, &earlier, bytes) == Some(true) {
                earlier
            } else {
                free(&format!("days/{date}.obsidian"), &taken, Some(pile))
            };
            taken.insert(alt.to_lowercase());
            moved.retain(|m| m.from != rel);
            moved.push(Moved {
                from: rel.clone(),
                to: alt.clone(),
                pile_had_day: true,
            });
            days_to.insert(rel, alt);
            changed = true;
        }
    }
    if changed {
        rewritten = rewrite_all(&texts, &days_to, &index);
    }

    // Every file, in order: days, then the rest where they were.
    let mut items = Vec::new();
    let mut links = 0;
    let mut notes_with_links = 0;
    let mut frontmatter_links = 0;
    let mut by_name = Vec::new();
    for (rel, size) in &files {
        let (to, kind) = match days_to.get(rel) {
            Some(to) => (to.clone(), Kind::Day(day_dates[rel.as_str()])),
            None if texts.contains_key(rel) => (rel.clone(), Kind::Note),
            None => (rel.clone(), Kind::File),
        };
        if !matches!(kind, Kind::Day(_)) && !taken.insert(to.to_lowercase()) {
            left.push(Left {
                path: rel.clone(),
                why: Why::DayHasName,
                files: 1,
            });
            continue;
        }
        let (text, n, front) = match rewritten.get(rel) {
            Some((t, n, front)) => (Some(t.clone()), *n, *front),
            None => (None, 0, 0),
        };
        frontmatter_links += front;
        let bytes: Option<Vec<u8>> = match &text {
            Some(t) => Some(t.as_bytes().to_vec()),
            None => texts.get(rel).map(|t| t.as_bytes().to_vec()),
        };
        let same = match &bytes {
            Some(b) => same_as_pile(pile, &to, b),
            None => same_file_as_pile(&vault.join(rel), &pile.join(&to)),
        };
        match same {
            Some(true) => {
                left.push(Left {
                    path: rel.clone(),
                    why: Why::AlreadyThere,
                    files: 1,
                });
                continue;
            }
            Some(false) => {
                left.push(Left {
                    path: rel.clone(),
                    why: Why::PileHasOther,
                    files: 1,
                });
                continue;
            }
            _ => {}
        }
        if n > 0 {
            links += n;
            notes_with_links += 1;
        }
        if let Kind::Day(_) = kind
            && let Some(source) = texts.get(rel)
        {
            by_name.extend(found_by_name(rel, &to, source, &index, &days_to));
        }
        items.push(Item {
            from: rel.clone(),
            to,
            kind,
            text,
            links: n,
            size: *size,
        });
    }
    items.sort_by_key(|i| (!matches!(i.kind, Kind::Day(_)), i.to.clone()));

    // What pile shows as text.
    let mut comments = (0, 0);
    let mut dataview = (0, 0);
    let mut templater = 0;
    let mut note_embeds = 0;
    let mut canvases = Vec::new();
    let mut bases = Vec::new();
    let mut excalidraw = Vec::new();
    for item in &items {
        let lower = item.from.to_lowercase();
        if lower.ends_with(".canvas") {
            canvases.push(item.from.clone());
        } else if lower.ends_with(".base") {
            bases.push(item.from.clone());
        }
        let Some(text) = texts.get(&item.from) else {
            if lower.ends_with(".excalidraw") {
                excalidraw.push(item.from.clone());
            }
            continue;
        };
        if lower.ends_with(".excalidraw.md") || frontmatter_has(text, "excalidraw-plugin:") {
            excalidraw.push(item.from.clone());
            continue;
        }
        let marks = scan::marks(text);
        if marks.comments > 0 {
            comments.0 += marks.comments;
            comments.1 += 1;
        }
        if marks.dataview > 0 {
            dataview.0 += marks.dataview;
            dataview.1 += 1;
        }
        if in_templates(&item.from) || template.as_deref() == Some(item.from.as_str()) {
            templater += marks.templater;
        }
        for found in scan::links(text) {
            if let Link::Wiki { embed: true, target, .. } = found.link
                && index.wiki(target, &item.from).is_some_and(|r| is_md(&r))
            {
                note_embeds += 1;
            }
        }
    }
    let brought: HashSet<&str> = items.iter().map(|i| i.from.as_str()).collect();
    let mut same_names: Vec<(String, Vec<String>)> = index
        .by_name
        .values()
        .filter_map(|paths| {
            let md: Vec<String> = paths
                .iter()
                .filter(|p| is_md(p) && brought.contains(p.as_str()) && !days_to.contains_key(*p))
                .cloned()
                .collect();
            (md.len() > 1).then(|| (file_stem(&md[0]).to_owned(), md))
        })
        .collect();
    same_names.sort();

    Ok(Plan {
        vault: vault.to_path_buf(),
        name,
        pile: pile.to_path_buf(),
        options: options.clone(),
        settings,
        format_problem,
        items,
        left,
        days: configured.len(),
        lookalikes,
        ambiguous,
        template,
        templates,
        moved,
        links,
        notes_with_links,
        frontmatter_links,
        comments,
        dataview,
        templater,
        note_embeds,
        canvases,
        bases,
        excalidraw,
        not_utf8,
        same_names,
        by_name,
        folders: folders.into_iter().collect(),
    })
}

fn is_md(rel: &str) -> bool {
    rel.len() > 3 && rel[rel.len() - 3..].eq_ignore_ascii_case(".md")
}

fn file_stem(rel: &str) -> &str {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    match file.rfind('.') {
        Some(dot) if dot > 0 => &file[..dot],
        _ => file,
    }
}

fn frontmatter_has(text: &str, key: &str) -> bool {
    scan::zones(text)
        .into_iter()
        .take_while(|(_, z)| *z == Zone::Frontmatter)
        .any(|(r, _)| text[r].trim_start().starts_with(key))
}

/// `base.md`, or `base 2.md`, `base 3.md`…: the first name neither the plan nor (when given) the
/// pile has.
fn free(base: &str, taken: &HashSet<String>, pile: Option<&Path>) -> String {
    for n in 1.. {
        let name = if n == 1 {
            format!("{base}.md")
        } else {
            format!("{base} {n}.md")
        };
        if !taken.contains(&name.to_lowercase())
            && pile.is_none_or(|p| std::fs::symlink_metadata(p.join(&name)).is_err())
        {
            return name;
        }
    }
    unreachable!()
}

/// Whether the pile's file at `to` holds `bytes`; `None` when the pile has nothing there.
fn same_as_pile(pile: &Path, to: &str, bytes: &[u8]) -> Option<bool> {
    let path = pile.join(to);
    std::fs::symlink_metadata(&path).ok()?;
    Some(std::fs::read(&path).is_ok_and(|b| b == bytes))
}

fn same_file_as_pile(from: &Path, to: &Path) -> Option<bool> {
    let theirs = std::fs::symlink_metadata(to).ok()?;
    let ours = std::fs::metadata(from).ok()?;
    if theirs.len() != ours.len() {
        return Some(false);
    }
    Some(matches!((std::fs::read(from), std::fs::read(to)), (Ok(a), Ok(b)) if a == b))
}

/// The vault's files, `/` between folders, sorted; what isn't brought in goes to `left`.
fn walk(
    vault: &Path,
    rel: &str,
    config: Option<&str>,
    files: &mut Vec<(String, u64)>,
    left: &mut Vec<Left>,
) {
    let dir = vault.join(rel);
    let mut entries: Vec<_> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries.filter_map(Result::ok).collect(),
        Err(e) => {
            left.push(Left {
                path: rel.to_owned(),
                why: Why::Unreadable(e.to_string()),
                files: 0,
            });
            return;
        }
    };
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let top = rel.is_empty();
        let mut skip = |why: Why, files: usize| {
            left.push(Left {
                path: path.clone(),
                why,
                files,
            })
        };
        if meta.file_type().is_symlink() {
            skip(Why::Symlink, 0);
            continue;
        }
        if name.starts_with('.') {
            if name == ".DS_Store" {
                continue;
            }
            if top && name == ".obsidian.vimrc" {
                files.push((path, meta.len()));
            } else if top && Some(name.as_str()) == config {
                skip(Why::Settings, count(&entry.path()));
            } else if top && name == ".trash" {
                skip(Why::Trash, count(&entry.path()));
            } else if name == ".git" || name == ".gitignore" {
                skip(Why::Git, count(&entry.path()));
            } else if let Some(real) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
                left.push(Left {
                    path: if rel.is_empty() {
                        real.to_owned()
                    } else {
                        format!("{rel}/{real}")
                    },
                    why: Why::NotDownloaded,
                    files: 1,
                });
            } else {
                skip(Why::Hidden, count(&entry.path()));
            }
            continue;
        }
        if meta.is_dir() {
            walk(vault, &path, config, files, left);
        } else if meta.is_file() {
            files.push((path, meta.len()));
        }
    }
}

/// Files in a folder, all the way down (1 for a file).
fn count(path: &Path) -> usize {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .map(|es| es.filter_map(Result::ok).map(|e| count(&e.path())).sum())
            .unwrap_or(0),
        Ok(_) => 1,
        Err(_) => 0,
    }
}

/// The vault's files, looked up the ways Obsidian finds a link's file.
struct Index {
    /// Lowercased path → path.
    by_path: HashMap<String, String>,
    /// Lowercased path without `.md` → the note's path.
    notes: HashMap<String, String>,
    /// Lowercased file name (notes without `.md`) → paths.
    by_name: HashMap<String, Vec<String>>,
}

impl Index {
    fn new(files: &[(String, u64)]) -> Index {
        let mut index = Index {
            by_path: HashMap::new(),
            notes: HashMap::new(),
            by_name: HashMap::new(),
        };
        for (rel, _) in files {
            index.by_path.insert(rel.to_lowercase(), rel.clone());
            let file = rel.rsplit('/').next().unwrap_or(rel);
            let name = if is_md(rel) {
                index
                    .notes
                    .insert(rel[..rel.len() - 3].to_lowercase(), rel.clone());
                &file[..file.len() - 3]
            } else {
                file
            };
            index.by_name.entry(name.to_lowercase()).or_default().push(rel.clone());
        }
        for paths in index.by_name.values_mut() {
            paths.sort_by_key(|p| (p.len(), p.clone()));
        }
        index
    }

    /// The file a wiki link `[[target]]` in `source` leads to, as Obsidian finds it: the path from
    /// the root, from the note's folder, then by name (the note's own folder first, then the
    /// shortest path), then a path ending in it.
    fn wiki(&self, target: &str, source: &str) -> Option<String> {
        let target = target.trim();
        if target.is_empty() {
            return None;
        }
        let lower = target.to_lowercase();
        let bare = lower.strip_suffix(".md").unwrap_or(&lower);
        let dir = parent(source).to_lowercase();
        let local = normalize(&join(&dir, bare))?;
        if let Some(found) = self
            .notes
            .get(bare)
            .or_else(|| self.by_path.get(&lower))
            .or_else(|| self.notes.get(&local))
            .or_else(|| self.by_path.get(&normalize(&join(&dir, &lower))?))
        {
            return Some(found.clone());
        }
        if !bare.contains('/') {
            let paths = self
                .by_name
                .get(bare)
                .or_else(|| self.by_name.get(&lower))?;
            return paths
                .iter()
                .find(|p| parent(p).eq_ignore_ascii_case(&dir))
                .or_else(|| paths.first())
                .cloned();
        }
        let suffix = format!("/{bare}");
        let mut ends: Vec<&String> = self
            .notes
            .iter()
            .filter(|(k, _)| k.ends_with(&suffix))
            .map(|(_, v)| v)
            .collect();
        ends.sort_by_key(|p| (p.len(), (*p).clone()));
        ends.first().map(|p| (*p).clone())
    }

    /// The file a Markdown link's destination in `source` leads to: from the note's folder, then
    /// from the root. `None` for web addresses.
    fn markdown(&self, dest: &str, source: &str) -> Option<String> {
        let decoded = scan::percent_decode(dest.split('#').next().unwrap_or(""));
        if decoded.is_empty() || has_scheme(&decoded) {
            return None;
        }
        let lower = decoded.to_lowercase();
        let lower = lower.strip_prefix('/').unwrap_or(&lower);
        let from_note = normalize(&join(&parent(source).to_lowercase(), lower));
        from_note
            .and_then(|p| self.by_path.get(&p))
            .or_else(|| self.by_path.get(&normalize(lower)?))
            .cloned()
    }
}

fn has_scheme(s: &str) -> bool {
    match s.find(':') {
        Some(colon) => {
            let scheme = &s[..colon];
            scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        }
        None => false,
    }
}

fn parent(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

fn join(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        rel.to_owned()
    } else {
        format!("{dir}/{rel}")
    }
}

/// `a/./b/../c` → `a/c`; `None` when it climbs out of the root.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// `to` written from the folder `from_dir`: `../days/2024-10-01.md`.
fn relative(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|p| !p.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<&str> = vec![".."; from.len() - common];
    out.extend(&to_parts[common..]);
    out.join("/")
}

/// Every note's text with its links to renamed days changed, for those that change: the text,
/// how many links changed, and how many in frontmatter were left.
fn rewrite_all(
    texts: &HashMap<String, String>,
    days_to: &BTreeMap<String, String>,
    index: &Index,
) -> HashMap<String, (String, usize, usize)> {
    let mut out = HashMap::new();
    for (rel, text) in texts {
        let to = days_to.get(rel).map_or(rel.as_str(), String::as_str);
        let mut front = 0;
        let (new, n) = scan::rewrite(text, |found| {
            let new = rewrite_link(found, rel, to, index, days_to);
            if new.is_some() && found.zone == Zone::Frontmatter {
                front += 1;
                return None;
            }
            new
        });
        if n > 0 || front > 0 {
            out.insert(rel.clone(), (if n > 0 { new } else { text.clone() }, n, front));
        }
    }
    out.retain(|_, (_, n, front)| *n > 0 || *front > 0);
    out
}

/// The new text of a link's replaceable part, when it leads to a day whose name changed.
fn rewrite_link(
    found: &Found<'_>,
    source: &str,
    source_to: &str,
    index: &Index,
    days_to: &BTreeMap<String, String>,
) -> Option<String> {
    match found.link {
        Link::Wiki {
            embed,
            target,
            part,
            shown,
            escaped,
        } => {
            let day = days_to.get(&index.wiki(target, source)?)?;
            let name = file_stem(day);
            let bare = target.trim();
            let bare = bare.strip_suffix(".md").unwrap_or(bare);
            if bare.eq_ignore_ascii_case(name) {
                return None;
            }
            let part = part.map(|p| format!("#{p}")).unwrap_or_default();
            let bar = if escaped { "\\|" } else { "|" };
            Some(match (embed, shown) {
                (true, None) => format!("{name}{part}"),
                (_, Some(shown)) => format!("{name}{part}{bar}{shown}"),
                (false, None) => format!("{name}{part}{bar}{target}{part}"),
            })
        }
        Link::Markdown { dest, angle, .. } => {
            let day = days_to.get(&index.markdown(dest, source)?)?;
            let part = dest.find('#').map(|i| &dest[i..]).unwrap_or("");
            let new = format!("{}{part}", relative(parent(source_to), day));
            if scan::percent_decode(dest) == new {
                return None;
            }
            Some(if angle || new.contains([' ', '(', ')', '<', '>']) {
                format!("<{new}>")
            } else {
                new
            })
        }
    }
}

/// Links and pictures in the day moved from `from` to `to` that pile, looking from `days/`, finds
/// only by their file name, which more than one file has: they may open another file.
fn found_by_name(
    from: &str,
    to: &str,
    text: &str,
    index: &Index,
    days_to: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let new_dir = parent(to);
    for found in scan::links(text) {
        if found.zone != Zone::Prose {
            continue;
        }
        let (target, wiki, written) = match found.link {
            Link::Wiki { target, .. } => (index.wiki(target, from), true, target),
            Link::Markdown { dest, .. } => (index.markdown(dest, from), false, dest),
        };
        let Some(target) = target else {
            continue;
        };
        if days_to.contains_key(&target) {
            continue;
        }
        // Where pile looks first: from the root and beside the note (wiki), beside the note and
        // from the root (Markdown).
        let decoded = scan::percent_decode(written.split('#').next().unwrap_or(""));
        let written = decoded.to_lowercase();
        let direct = [
            normalize(&written),
            normalize(&join(&new_dir.to_lowercase(), &written)),
        ];
        let lands = direct.iter().flatten().any(|p| {
            index.by_path.get(p) == Some(&target)
                || (wiki && index.notes.get(p) == Some(&target))
        });
        if lands {
            continue;
        }
        let name = target.rsplit('/').next().unwrap_or(&target);
        let name = if is_md(name) { &name[..name.len() - 3] } else { name };
        if index.by_name.get(&name.to_lowercase()).is_some_and(|p| p.len() > 1) {
            out.push(format!("{to}: {written} → {target}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_relative_and_normalized() {
        assert_eq!(relative("Work", "days/2024-10-01.md"), "../days/2024-10-01.md");
        assert_eq!(relative("", "days/2024-10-01.md"), "days/2024-10-01.md");
        assert_eq!(relative("days", "days/2024-10-01.md"), "2024-10-01.md");
        assert_eq!(relative("a/b", "a/c/x.md"), "../c/x.md");
        assert_eq!(normalize("a/./b/../c"), Some("a/c".into()));
        assert_eq!(normalize("../x"), None);
        assert!(has_scheme("https://x.org"));
        assert!(has_scheme("mailto:a@b"));
        assert!(!has_scheme("Notes/a.md"));
    }
}
