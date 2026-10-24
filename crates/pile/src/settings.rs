//! `.pile/settings.json`: what pile remembers between launches that isn't writing: the editor's
//! keys and text size, the agent's endpoint and model (its key is in the macOS keychain, never
//! here) and the folder snapshots go to.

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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    /// Vim keys in the page (`crate::vim`).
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
