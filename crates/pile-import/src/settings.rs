//! What an Obsidian vault's settings say about its files (`docs/research/import-obsidian.md` §2.1,
//! §4.1): where its daily notes are and how they're named, and where its attachments go. Read
//! from the config folder (`.obsidian/`, or another `.obsidian…` folder a vault was given), never
//! written.

use std::path::Path;

use serde_json::Value;

use crate::moment::Format;

/// Where the daily-note settings came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DailySource {
    /// The Periodic Notes plugin, its daily notes turned on.
    PeriodicNotes,
    /// Obsidian's Daily notes (`daily-notes.json`).
    DailyNotes,
}

/// How the vault names its daily notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daily {
    pub source: DailySource,
    /// From the vault's root, no slashes around; empty for the root.
    pub folder: String,
    /// The moment.js format, `YYYY-MM-DD` when none is set.
    pub format: String,
    /// The day template's path from the root, without `.md`.
    pub template: Option<String>,
}

impl Daily {
    pub fn format(&self) -> Result<Format, String> {
        Format::parse(&self.format)
    }
}

/// Where Obsidian puts a dropped picture (`attachmentFolderPath`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attachments {
    /// `/`: the vault's root.
    Root,
    /// `./`: beside the note.
    BesideNote,
    /// `./name`: a folder beside the note.
    BesideNoteIn(String),
    /// A folder of its own (`Assets`).
    Folder(String),
}

/// The settings an import needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The config folder's name (`.obsidian`); `None` for a folder that isn't a vault yet.
    pub config: Option<String>,
    pub daily: Option<Daily>,
    pub attachments: Attachments,
    /// The Templates plugin's folder.
    pub templates: Option<String>,
}

impl Settings {
    pub fn read(vault: &Path) -> Settings {
        let config = config_folder(vault);
        let dir = config.as_ref().map(|c| vault.join(c));
        let json = |name: &str| -> Option<Value> {
            let text = std::fs::read_to_string(dir.as_ref()?.join(name)).ok()?;
            serde_json::from_str(&text).ok()
        };
        let app = json("app.json").unwrap_or(Value::Null);
        let new_notes = match app.get("newFileLocation").and_then(Value::as_str) {
            Some("folder") => folder(app.get("newFileFolderPath")),
            _ => String::new(),
        };
        let daily = periodic(json("community-plugins.json"), json("plugins/periodic-notes/data.json"))
            .or_else(|| {
                let d = json("daily-notes.json")?;
                Some(Daily {
                    source: DailySource::DailyNotes,
                    folder: folder(d.get("folder")),
                    format: non_empty(d.get("format")).unwrap_or_else(|| "YYYY-MM-DD".into()),
                    template: template(d.get("template")),
                })
            })
            .map(|mut d| {
                if d.folder.is_empty() {
                    d.folder = new_notes.clone();
                }
                d
            });
        let attachments = match app.get("attachmentFolderPath").and_then(Value::as_str) {
            None | Some("" | "/") => Attachments::Root,
            Some("." | "./") => Attachments::BesideNote,
            Some(p) if p.starts_with("./") => {
                Attachments::BesideNoteIn(p[2..].trim_matches('/').to_owned())
            }
            Some(p) => Attachments::Folder(p.trim_matches('/').to_owned()),
        };
        let templates = json("templates.json")
            .map(|t| folder(t.get("folder")))
            .filter(|f| !f.is_empty());
        Settings {
            config,
            daily,
            attachments,
            templates,
        }
    }
}

/// `.obsidian`, else the first `.obsidian…` folder (a vault given its own config folder).
fn config_folder(vault: &Path) -> Option<String> {
    if vault.join(".obsidian").is_dir() {
        return Some(".obsidian".into());
    }
    let mut names: Vec<String> = std::fs::read_dir(vault)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(".obsidian"))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// Periodic Notes' daily settings, when they're on: 0.0.17's `daily`, or the 1.0 beta's
/// `calendarSets[].day`.
fn periodic(plugins: Option<Value>, data: Option<Value>) -> Option<Daily> {
    let data = data?;
    if let Some(Value::Array(on)) = plugins
        && !on.iter().any(|p| p.as_str() == Some("periodic-notes"))
    {
        return None;
    }
    let day = data.get("daily").cloned().or_else(|| {
        let sets = data.get("calendarSets")?.as_array()?;
        let active = data.get("activeCalendarSet").and_then(Value::as_str);
        let set = sets
            .iter()
            .find(|s| active.is_some() && s.get("id").and_then(Value::as_str) == active)
            .or_else(|| sets.first())?;
        set.get("day").cloned()
    })?;
    if day.get("enabled").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    Some(Daily {
        source: DailySource::PeriodicNotes,
        folder: folder(day.get("folder")),
        format: non_empty(day.get("format")).unwrap_or_else(|| "YYYY-MM-DD".into()),
        template: template(day.get("template").or_else(|| day.get("templatePath"))),
    })
}

fn non_empty(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn folder(v: Option<&Value>) -> String {
    non_empty(v)
        .map(|f| f.trim_matches('/').to_owned())
        .unwrap_or_default()
}

fn template(v: Option<&Value>) -> Option<String> {
    let t = non_empty(v)?;
    let t = t.trim_matches('/');
    Some(t.strip_suffix(".md").unwrap_or(t).to_owned())
}
