//! `.pile/settings.json`: what pile remembers between launches that isn't writing: the editor's
//! options and the agent's endpoint and model (its key is in the macOS keychain, never here).

use std::io;

use pile_core::PileDir;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub editor: EditorSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSettings>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    /// Line numbers in the left margin.
    #[serde(default = "yes")]
    pub line_numbers: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self { line_numbers: true }
    }
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentSettings {
    pub base_url: String,
    pub model: String,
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
