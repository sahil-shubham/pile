//! `.pile/settings.json`: what pile remembers between launches that isn't writing: the editor's
//! keys and text size, the agent's endpoint and model (its key is in the macOS keychain, never
//! here), the folder snapshots go to and whether pile checks for updates.

use std::io;
use std::path::PathBuf;

use pile_core::PileDir;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub editor: EditorSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<BackupSettings>,
    #[serde(default)]
    pub update: UpdateSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    /// Vim keys in the page (the `pile-vim` crate).
    #[serde(default)]
    pub vim: bool,
    /// The page's text size in points (View → Bigger / Smaller / Actual Size). Settings written
    /// before it existed read as the actual size.
    #[serde(default = "actual_text_size")]
    pub text_size: f32,
    /// Line numbers in code blocks (View → Line Numbers). Settings written before it existed
    /// read as off.
    #[serde(default)]
    pub line_numbers: bool,
    /// Focus mode (View → Focus Mode): everything outside the caret's block fades. Settings
    /// written before it existed read as off.
    #[serde(default)]
    pub focus: bool,
    /// Typewriter mode (View → Typewriter Mode): the caret's line kept at the window's middle.
    #[serde(default)]
    pub typewriter: bool,
    /// Whether turning focus mode on has been explained once (row 123: Typora's users took the
    /// modes for bugs).
    #[serde(default)]
    pub focus_explained: bool,
    /// The same for typewriter mode.
    #[serde(default)]
    pub typewriter_explained: bool,
    /// The same for private mode (`private`).
    #[serde(default)]
    pub private_explained: bool,
    /// Whether the line's age ("You, just now") has been explained, the first time it showed.
    #[serde(default)]
    pub line_age_explained: bool,
    /// Whether anything has been written in this pile since the welcome existed: once it has, the
    /// welcome on a new pile's first page never comes back (`welcome`).
    #[serde(default)]
    pub welcomed: bool,
    /// The keys the empty-day hint names that have been used, by name (`welcome::Key`): the hint
    /// stops once each has been.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hint_keys_used: Vec<String>,
    /// Where images show (View → Image Previews): in the page, under their lines, or only under
    /// the caret's line while it's on one. Settings written before it existed read as in the page.
    #[serde(default)]
    pub image_previews: ImagePreviews,
}

/// Where images show (PLAN-editor E6, decided with Sahil 2026-10-25: "both, a setting").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImagePreviews {
    /// Each image in a row under the line that holds it.
    #[default]
    InPage,
    /// The references stay text; the caret's line shows its image in a card under it.
    UnderCaretLine,
}

impl ImagePreviews {
    /// What the editor is told.
    pub fn placement(self) -> pile_editor::ImagePlacement {
        match self {
            ImagePreviews::InPage => pile_editor::ImagePlacement::InPage,
            ImagePreviews::UnderCaretLine => pile_editor::ImagePlacement::UnderCaretLine,
        }
    }
}

impl Default for EditorSettings {
    fn default() -> Self {
        EditorSettings {
            vim: false,
            text_size: actual_text_size(),
            line_numbers: false,
            focus: false,
            typewriter: false,
            focus_explained: false,
            typewriter_explained: false,
            private_explained: false,
            line_age_explained: false,
            welcomed: false,
            hint_keys_used: Vec::new(),
            image_previews: ImagePreviews::InPage,
        }
    }
}

fn actual_text_size() -> f32 {
    crate::style::ACTUAL_TEXT_SIZE
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentSettings {
    pub base_url: String,
    pub model: String,
}

/// Absent: no backups.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupSettings {
    /// Where snapshots of the pile go (`pile_core::backup`), chosen in pile → Backup Folder….
    pub folder: PathBuf,
}

/// In-app updates (`update`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateSettings {
    /// The daily check for a newer pile (Settings → Updates). On unless turned off: settings
    /// written before it existed read as on.
    #[serde(default = "on")]
    pub check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { check: true }
    }
}

fn on() -> bool {
    true
}

impl Settings {
    /// Missing or unreadable settings are the defaults: pile opens either way.
    pub fn load(pile: &PileDir) -> Self {
        std::fs::read(pile.private().join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, pile: &PileDir) -> io::Result<()> {
        let mut json = serde_json::to_vec_pretty(self)?;
        json.push(b'\n');
        pile_core::save::write_atomic(&pile.private().join("settings.json"), &json).map(|_| ())
    }
}
