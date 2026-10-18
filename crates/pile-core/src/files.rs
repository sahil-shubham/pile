//! What's in a folder, for quick open, search and the sidebar. Hidden entries (a leading `.`,
//! which includes pile's own `.pile/`), build folders and what `.gitignore` excludes are left out.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Folders that are never notes and can be huge.
const SKIP: &[&str] = &["node_modules", "target"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the folder that was listed.
    pub path: PathBuf,
    pub is_dir: bool,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

fn shown(name: &str) -> bool {
    !name.starts_with('.') && !SKIP.contains(&name)
}

/// One level of `dir`: folders first, then files, each by name. Symlinks are followed for the
/// kind but not listed into.
pub fn children(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|e| shown(&e.file_name().to_string_lossy()))
        .filter_map(|e| {
            let meta = std::fs::metadata(e.path()).ok()?;
            Some(Entry {
                path: PathBuf::from(e.file_name()),
                is_dir: meta.is_dir(),
                modified: meta.modified().ok(),
                size: meta.len(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natural_key(&a.path).cmp(&natural_key(&b.path)))
    });
    Ok(entries)
}

fn natural_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Every file under `root` (not folders), relative to it, up to `limit` files, by path. Doesn't
/// follow symlinked folders, so a link loop can't run away.
pub fn walk(root: &Path, limit: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    for entry in walker(root).filter_map(Result::ok) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(root) else {
            continue;
        };
        let meta = entry.metadata().ok();
        out.push(Entry {
            path: path.to_path_buf(),
            is_dir: false,
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            size: meta.map_or(0, |m| m.len()),
        });
        if out.len() >= limit {
            break;
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Every file under `root`, as `walk` finds them, with no limit, and what couldn't be read
/// (a folder pile may not list): for work that must reach every file, and know when it didn't.
pub fn walk_all(root: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut problems) = (Vec::new(), Vec::new());
    for entry in walker(root) {
        match entry {
            Ok(entry) if entry.file_type().is_some_and(|t| t.is_file()) => {
                if let Ok(path) = entry.path().strip_prefix(root) {
                    files.push(path.to_path_buf());
                }
            }
            Ok(_) => {}
            Err(error) => problems.push(error.to_string()),
        }
    }
    files.sort();
    (files, problems)
}

/// The walk quick open and search share: ripgrep's rules (hidden entries and `.gitignore`d ones
/// skipped, symlinks not followed) plus pile's build folders. The root itself is always walked,
/// even if its name starts with a dot.
fn walker(root: &Path) -> ignore::Walk {
    ignore::WalkBuilder::new(root)
        .hidden(true)
        .follow_links(false)
        .filter_entry(|e| e.depth() == 0 || shown(&e.file_name().to_string_lossy()))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn hidden_and_build_folders_are_left_out_and_folders_come_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for d in [
            "days",
            ".pile",
            ".git",
            "node_modules",
            "notes/sub",
            "Archive",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in [
            "b.md",
            "A.md",
            ".DS_Store",
            "days/2026-10-09.md",
            ".pile/perf.jsonl",
            "node_modules/x.js",
            "notes/sub/deep.md",
        ] {
            fs::write(root.join(f), "x").unwrap();
        }
        std::os::unix::fs::symlink(root, root.join("notes/loop")).unwrap();

        let names: Vec<String> = children(root)
            .unwrap()
            .iter()
            .map(|e| e.path.display().to_string())
            .collect();
        assert_eq!(names, ["Archive", "days", "notes", "A.md", "b.md"]);

        let files: Vec<String> = walk(root, 100)
            .iter()
            .map(|e| e.path.display().to_string())
            .collect();
        assert_eq!(
            files,
            ["A.md", "b.md", "days/2026-10-09.md", "notes/sub/deep.md"]
        );
        assert_eq!(walk(root, 2).len(), 2);
    }

    #[test]
    fn gitignored_files_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join(".gitignore"), "build/\n*.log\n").unwrap();
        for f in ["note.md", "build/out.md", "run.log"] {
            fs::write(root.join(f), "x").unwrap();
        }
        let files: Vec<String> = walk(root, 100)
            .iter()
            .map(|e| e.path.display().to_string())
            .collect();
        assert_eq!(files, ["note.md"]);
    }
}
