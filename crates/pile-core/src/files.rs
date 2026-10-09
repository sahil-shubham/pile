//! What's in a folder, for quick open and the sidebar. Hidden entries (a leading `.`, which
//! includes pile's own `.pile/`) and build folders are left out.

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

/// Every file under `root` (not folders), relative to it, up to `limit` files. Doesn't follow
/// symlinked folders, so a link loop can't run away.
pub fn walk(root: &Path, limit: usize) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(read) = std::fs::read_dir(root.join(&rel)) else {
            continue;
        };
        for entry in read.filter_map(Result::ok) {
            let name = entry.file_name();
            if !shown(&name.to_string_lossy()) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = rel.join(&name);
            if kind.is_dir() {
                stack.push(path);
            } else if let Ok(meta) = std::fs::metadata(entry.path())
                && meta.is_file()
            {
                out.push(Entry {
                    path,
                    is_dir: false,
                    modified: meta.modified().ok(),
                    size: meta.len(),
                });
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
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
}
