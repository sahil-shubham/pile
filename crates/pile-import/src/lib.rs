//! Bringing an Obsidian vault into a pile (`docs/research/import-obsidian.md` §9, v1): the vault is
//! read, never written; its files are copied in with their folders, at the pile's root; its daily
//! notes, found from its own settings the way Obsidian finds them, become `days/YYYY-MM-DD.md`;
//! links to those days are pointed at the new names, keeping the words they show; nothing else in
//! a note changes. `plan` works out all of it without writing anything (`pile import obsidian
//! --dry-run`, the summary in File → Import from Obsidian…); `apply` does it.

pub mod apply;
pub mod moment;
pub mod plan;
pub mod report;
pub mod scan;
pub mod settings;

pub use apply::{Done, apply};
pub use plan::{Item, Kind, Options, Plan, Why, plan};

/// The vaults Obsidian knows on this Mac (`~/Library/Application Support/obsidian/obsidian.json`),
/// those that still exist, most recently opened first.
pub fn known_vaults() -> Vec<std::path::PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let file = std::path::Path::new(&home).join("Library/Application Support/obsidian/obsidian.json");
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut vaults: Vec<(i64, std::path::PathBuf)> = json
        .get("vaults")
        .and_then(|v| v.as_object())
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(|v| {
            let path = std::path::PathBuf::from(v.get("path")?.as_str()?);
            let ts = v.get("ts").and_then(|t| t.as_i64()).unwrap_or(0);
            path.is_dir().then_some((ts, path))
        })
        .collect();
    vaults.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    vaults.into_iter().map(|(_, p)| p).collect()
}
