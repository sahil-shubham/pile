//! Threads on disk: `.pile/threads/<ulid>.jsonl`, append-only, one JSON record per line:
//!
//! | `kind` | Fields |
//! |---|---|
//! | `user` | `text`, `quote` (`page`, `text`) if the thread started from a selection |
//! | `request` | `url`, `body`: exactly what was sent (the key travels in a header and is never stored) |
//! | `assistant` | `text`, `tool_calls` |
//! | `tool` | `id`, `name`, `result` |
//! | `usage` | `prompt_tokens`, `completion_tokens` |
//! | `error` / `stopped` | `text` |
//!
//! Every record has `at` (local time, RFC 9557).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub struct ThreadFile {
    path: PathBuf,
    file: File,
}

impl ThreadFile {
    pub fn create(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.jsonl", ulid::Ulid::generate()));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(&path)?;
        Ok(Self { path, file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one record. Each is a single `write` of a whole line, so a crash leaves at most
    /// a torn last line, which readers skip.
    pub fn append(&mut self, kind: &str, mut record: Value) -> io::Result<()> {
        record["kind"] = kind.into();
        record["at"] = jiff::Zoned::now().to_string().into();
        let mut line = serde_json::to_string(&record)?;
        line.push('\n');
        self.file.write_all(line.as_bytes())
    }
}

/// The records of a thread, skipping a torn last line.
pub fn read(path: &Path) -> io::Result<Vec<Value>> {
    Ok(fs::read_to_string(path)?
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect())
}

pub fn quote(page: &str, text: &str) -> Value {
    json!({ "page": page, "text": text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_append_and_a_torn_line_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let mut thread = ThreadFile::create(dir.path()).unwrap();
        thread
            .append(
                "user",
                json!({"text": "hi", "quote": quote("days/x.md", "q")}),
            )
            .unwrap();
        thread
            .append("assistant", json!({"text": "hello"}))
            .unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(thread.path())
            .unwrap()
            .write_all(b"{\"kind\":\"ass")
            .unwrap();
        let records = read(thread.path()).unwrap();
        let kinds: Vec<&str> = records
            .iter()
            .map(|r| r["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["user", "assistant"]);
        assert_eq!(records[0]["quote"]["page"], "days/x.md");
        assert!(records[0]["at"].as_str().unwrap().starts_with("20"));
    }
}
