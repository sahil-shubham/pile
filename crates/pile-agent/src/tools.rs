//! What the agent can do. Four tools read the pile and one, `manual`, reads pile's own manual;
//! one, `note_feedback`, appends to `agent/feedback.md`, and nothing else in this module writes
//! anything.
//!
//! Scope: paths resolve inside the pile root (symlinks are followed, then checked). A deny list
//! beats scope: `.env*`, `*.pem`, `*.key`, `id_*` and the app-private `.pile/`.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

const MAX_LINES: usize = 2_000;
const MAX_HITS: usize = 200;
const MAX_SEARCH_BYTES: u64 = 2 * 1024 * 1024;

pub const FEEDBACK: &str = "agent/feedback.md";

/// pile's manual as the app makes it (`pile::manual`), from the app itself: what the `manual` tool
/// reads.
#[derive(Clone, Debug, Default)]
pub struct Manual {
    pub sections: Vec<ManualSection>,
}

/// A section of the manual: its id, its title and its text, in Markdown.
#[derive(Clone, Debug)]
pub struct ManualSection {
    pub id: String,
    pub title: String,
    pub markdown: String,
}

pub struct Tools {
    root: PathBuf,
    /// Files open in pile, as they are on screen (newer than the disk by up to a save).
    open: Vec<(PathBuf, String)>,
    /// The page the thread was started from, relative to the root, for feedback entries.
    page: Option<String>,
    manual: Arc<Manual>,
}

impl Tools {
    pub fn new(root: &Path) -> Self {
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        Self {
            root,
            open: Vec::new(),
            page: None,
            manual: Arc::default(),
        }
    }

    /// The text of a file open in pile; `read_file` and `search` see it instead of the disk.
    pub fn with_open(mut self, path: &Path, text: String) -> Self {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.page = path
            .strip_prefix(&self.root)
            .ok()
            .map(|p| p.display().to_string());
        self.open.push((path, text));
        self
    }

    /// The manual the `manual` tool reads.
    pub fn with_manual(mut self, manual: Arc<Manual>) -> Self {
        self.manual = manual;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Function definitions for the request's `tools`.
    pub fn definitions() -> Vec<Value> {
        let function = |name: &str, description: &str, properties: Value, required: &[&str]| {
            json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": description,
                    "parameters": { "type": "object", "properties": properties, "required": required },
                },
            })
        };
        vec![
            function(
                "read_file",
                "Read a text file in the pile. Paths are relative to the pile folder (e.g. days/2026-10-09.md). Lines are numbered from 1; at most 2000 per call.",
                json!({
                    "path": { "type": "string" },
                    "start_line": { "type": "integer" },
                    "end_line": { "type": "integer" },
                }),
                &["path"],
            ),
            function(
                "list",
                "List a folder in the pile: names, kinds and sizes. Use \"\" for the pile folder itself.",
                json!({ "path": { "type": "string" } }),
                &["path"],
            ),
            function(
                "search",
                "Find lines containing some text (case-insensitive) across the pile, or under a folder. At most 200 hits.",
                json!({ "query": { "type": "string" }, "path": { "type": "string" } }),
                &["query"],
            ),
            function(
                "read_skill",
                "Read a skill's SKILL.md and list its files. Read those files with read_file.",
                json!({ "name": { "type": "string" } }),
                &["name"],
            ),
            function(
                "note_feedback",
                "Write down feedback the person gives about pile itself (the app: how it looks, feels, works or fails), so it isn't lost. Only for feedback about pile, not their notes. Appends to agent/feedback.md; tell them you noted it.",
                json!({
                    "text": { "type": "string", "description": "The feedback, in their words where possible." },
                    "about": { "type": "string", "description": "One or two words: what part of pile it's about." },
                }),
                &["text"],
            ),
            function(
                "manual",
                "pile's own manual, made from the app itself: what pile can do and how (today's page and notes, where files go, saving and history, the editor, finding things, sync and backup, sharing, Vim keys, the agent), every menu command with its keys, every setting and every command-line command. Call it without a section for the list of sections, then with a section's id to read that section. Use it whenever they ask what pile can do, how to do something in pile, or what a key, menu item or setting does, and answer from it rather than from memory.",
                json!({
                    "section": { "type": "string", "description": "A section's id from the list; leave it out for the list." },
                }),
                &[],
            ),
        ]
    }

    /// Runs a tool. Errors come back as text for the model, which can correct itself.
    pub fn call(&self, name: &str, arguments: &str) -> String {
        let args: Value = match serde_json::from_str(arguments) {
            Ok(args) => args,
            Err(e) => return format!("error: arguments aren't JSON ({e})"),
        };
        let str_arg = |key: &str| args.get(key).and_then(Value::as_str);
        let result = match name {
            "read_file" => match str_arg("path") {
                Some(path) => self.read_file(
                    path,
                    args.get("start_line")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize),
                    args.get("end_line")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize),
                ),
                None => Err("path is required".into()),
            },
            "list" => self.list(str_arg("path").unwrap_or("")),
            "search" => match str_arg("query") {
                Some(query) => self.search(query, str_arg("path").unwrap_or("")),
                None => Err("query is required".into()),
            },
            "read_skill" => match str_arg("name") {
                Some(skill) => self.read_skill(skill),
                None => Err("name is required".into()),
            },
            "note_feedback" => match str_arg("text") {
                Some(text) => self.note_feedback(text, str_arg("about"), &jiff::Zoned::now()),
                None => Err("text is required".into()),
            },
            "manual" => self.manual(str_arg("section").unwrap_or("")),
            _ => Err(format!("there is no tool called {name}")),
        };
        result.unwrap_or_else(|e| format!("error: {e}"))
    }

    /// A path that may be read: inside the pile (and not denied), or the file the thread was
    /// started from wherever it is.
    fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        let joined = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.root.join(path)
        };
        let real = joined
            .canonicalize()
            .map_err(|_| format!("{path} doesn't exist"))?;
        if self.open.iter().any(|(p, _)| *p == real) {
            return Ok(real);
        }
        let inside = real
            .strip_prefix(&self.root)
            .map_err(|_| format!("{path} is outside the pile"))?;
        if denied(inside) {
            return Err(format!("{path} is private"));
        }
        Ok(real)
    }

    fn text_of(&self, path: &Path) -> Result<String, String> {
        if let Some((_, text)) = self.open.iter().find(|(p, _)| p == path) {
            return Ok(text.clone());
        }
        fs::read_to_string(path).map_err(|e| format!("can't read it as text ({e})"))
    }

    fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    fn read_file(
        &self,
        path: &str,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Result<String, String> {
        let real = self.resolve(path)?;
        if real.is_dir() {
            return Err(format!("{path} is a folder; use list"));
        }
        let text = self.text_of(&real)?;
        let total = text.lines().count();
        let start = start.unwrap_or(1).max(1);
        let end = end.unwrap_or(total).min(start + MAX_LINES - 1).min(total);
        let mut out = String::new();
        for (i, line) in text
            .lines()
            .enumerate()
            .skip(start - 1)
            .take(end.saturating_sub(start - 1))
        {
            out.push_str(&format!("{}\t{line}\n", i + 1));
        }
        if end < total {
            out.push_str(&format!("[lines {start}-{end} of {total}]\n"));
        }
        if out.is_empty() {
            out = if total == 0 {
                "[empty file]".into()
            } else {
                format!("[the file has {total} lines]")
            };
        }
        Ok(out)
    }

    fn list(&self, path: &str) -> Result<String, String> {
        let real = self.resolve(path)?;
        let mut entries: Vec<(String, String)> = fs::read_dir(&real)
            .map_err(|e| format!("can't list it ({e})"))?
            .filter_map(Result::ok)
            .filter(|e| {
                let path = e.path();
                !denied(path.strip_prefix(&self.root).unwrap_or(&path))
            })
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let kind = match e.metadata() {
                    Ok(m) if m.is_dir() => "folder".to_owned(),
                    Ok(m) => format!("{} bytes", m.len()),
                    Err(_) => "?".to_owned(),
                };
                (name, kind)
            })
            .collect();
        entries.sort();
        if entries.is_empty() {
            return Ok("[empty]".into());
        }
        Ok(entries
            .into_iter()
            .map(|(n, k)| format!("{n}\t{k}\n"))
            .collect())
    }

    fn search(&self, query: &str, path: &str) -> Result<String, String> {
        if query.is_empty() {
            return Err("query is empty".into());
        }
        let needle = query.to_lowercase();
        let mut hits = Vec::new();
        let mut stack = vec![self.resolve(path)?];
        while let Some(dir) = stack.pop() {
            if dir.is_file() {
                self.search_file(&dir, &needle, &mut hits);
                continue;
            }
            let Ok(read) = fs::read_dir(&dir) else {
                continue;
            };
            let mut entries: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
            entries.sort();
            for entry in entries.into_iter().rev() {
                let rel = entry.strip_prefix(&self.root).unwrap_or(&entry);
                let hidden = entry
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'));
                if denied(rel) || hidden || entry.is_symlink() {
                    continue;
                }
                stack.push(entry);
            }
            if hits.len() >= MAX_HITS {
                break;
            }
        }
        if hits.is_empty() {
            return Ok(format!("no lines contain \"{query}\""));
        }
        let more = if hits.len() >= MAX_HITS {
            "\n[stopped at 200 hits]"
        } else {
            ""
        };
        hits.truncate(MAX_HITS);
        Ok(hits.join("\n") + more)
    }

    fn search_file(&self, path: &Path, needle: &str, hits: &mut Vec<String>) {
        if fs::metadata(path).is_ok_and(|m| m.len() > MAX_SEARCH_BYTES) {
            return;
        }
        let Ok(text) = self.text_of(path) else { return };
        let shown = self.display(path);
        for (i, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(needle) {
                hits.push(format!("{shown}:{}: {}", i + 1, line.trim()));
                if hits.len() >= MAX_HITS {
                    return;
                }
            }
        }
    }

    fn read_skill(&self, name: &str) -> Result<String, String> {
        if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
            return Err(format!("{name} isn't a skill name"));
        }
        let dir = format!("agent/skills/{name}");
        let skill = self
            .resolve(&format!("{dir}/SKILL.md"))
            .map_err(|_| format!("no skill called {name}"))?;
        let body = fs::read_to_string(&skill).map_err(|e| e.to_string())?;
        let mut files = Vec::new();
        let mut stack = vec![skill.parent().unwrap_or(&self.root).to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in fs::read_dir(&d)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
            {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p != skill {
                    files.push(self.display(&p));
                }
            }
        }
        files.sort();
        let list = if files.is_empty() {
            "(none)".to_owned()
        } else {
            files.join("\n")
        };
        Ok(format!("{body}\n\n---\nFiles in {dir}:\n{list}"))
    }

    /// The one write: appends a dated entry to `agent/feedback.md`.
    fn note_feedback(
        &self,
        text: &str,
        about: Option<&str>,
        at: &jiff::Zoned,
    ) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("the feedback is empty".into());
        }
        let path = self.root.join(FEEDBACK);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let existing = fs::read(&path).unwrap_or_default();
        let mut entry = String::new();
        if existing.is_empty() {
            entry.push_str("# Feedback\n\nWhat you told pile's agent about pile while using it. Newest last; edit freely.\n");
        }
        if !existing.ends_with(b"\n\n") {
            entry.push('\n');
        }
        let when = at.strftime("%Y-%m-%d %H:%M");
        match about.map(str::trim).filter(|a| !a.is_empty()) {
            Some(about) => entry.push_str(&format!("## {when} · {about}\n")),
            None => entry.push_str(&format!("## {when}\n")),
        }
        entry.push_str(text);
        if let Some(page) = &self.page {
            entry.push_str(&format!(" (said while in {page})"));
        }
        entry.push('\n');
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("can't open {FEEDBACK} ({e})"))?;
        file.write_all(entry.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(format!("Noted in {FEEDBACK}."))
    }

    /// The manual's sections, one a line, or one section by its id (or its title).
    fn manual(&self, section: &str) -> Result<String, String> {
        let sections = &self.manual.sections;
        if sections.is_empty() {
            return Err("the manual isn't available here".into());
        }
        let section = section.trim();
        if section.is_empty() {
            let mut list = String::from("The manual's sections, as id: title. Read one by its id.\n");
            for s in sections {
                list.push_str(&format!("\n{}: {}", s.id, s.title));
            }
            return Ok(list);
        }
        sections
            .iter()
            .find(|s| s.id == section)
            .or_else(|| sections.iter().find(|s| s.title.eq_ignore_ascii_case(section)))
            .map(|s| format!("# {}\n\n{}", s.title, s.markdown))
            .ok_or_else(|| {
                let ids: Vec<&str> = sections.iter().map(|s| s.id.as_str()).collect();
                format!("there's no section {section}; the sections are {}", ids.join(", "))
            })
    }
}

/// The deny list, applied to a path relative to the pile root.
fn denied(rel: &Path) -> bool {
    rel.components().enumerate().any(|(i, c)| {
        let Component::Normal(name) = c else {
            return false;
        };
        let name = name.to_string_lossy();
        (i == 0 && name == ".pile")
            || name.starts_with(".env")
            || name.ends_with(".pem")
            || name.ends_with(".key")
            || name.starts_with("id_")
    })
}

/// `name` and `description` from each `agent/skills/*/SKILL.md`'s frontmatter.
pub fn skill_index(root: &Path) -> Vec<(String, String)> {
    let mut skills: Vec<(String, String)> = fs::read_dir(root.join("agent/skills"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let text = fs::read_to_string(entry.path().join("SKILL.md")).ok()?;
            let front = text.strip_prefix("---\n")?.split("\n---").next()?;
            let field = |key: &str| {
                front.lines().find_map(|l| {
                    l.strip_prefix(key)?
                        .strip_prefix(':')
                        .map(|v| v.trim().trim_matches('"').to_owned())
                })
            };
            let folder = entry.file_name().to_string_lossy().into_owned();
            Some((
                field("name").unwrap_or(folder),
                field("description").unwrap_or_default(),
            ))
        })
        .collect();
    skills.sort();
    skills
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pile() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("days")).unwrap();
        fs::create_dir_all(root.join(".pile/threads")).unwrap();
        fs::create_dir_all(root.join("agent/skills/weekly")).unwrap();
        fs::write(root.join("days/2026-10-09.md"), "one\ntwo Apples\nthree\n").unwrap();
        fs::write(root.join(".env"), "SECRET=1").unwrap();
        fs::write(root.join("days/id_rsa"), "apples").unwrap();
        fs::write(root.join(".pile/threads/x.jsonl"), "apples").unwrap();
        fs::write(
            root.join("agent/skills/weekly/SKILL.md"),
            "---\nname: weekly\ndescription: \"Summarise a week\"\n---\nRead seven days.",
        )
        .unwrap();
        fs::write(root.join("agent/skills/weekly/template.md"), "# Week").unwrap();
        dir
    }

    fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().filter_map(Result::ok) {
                if e.path().is_dir() {
                    stack.push(e.path());
                } else {
                    out.push((e.path(), fs::read(e.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn reads_lists_and_searches_inside_the_pile_only() {
        let dir = pile();
        let tools = Tools::new(dir.path());
        assert_eq!(
            tools.call(
                "read_file",
                r#"{"path":"days/2026-10-09.md","start_line":2,"end_line":2}"#
            ),
            "2\ttwo Apples\n[lines 2-2 of 3]\n"
        );
        assert_eq!(
            tools.call("search", r#"{"query":"apples"}"#),
            "days/2026-10-09.md:2: two Apples"
        );
        assert_eq!(
            tools.call("list", r#"{"path":""}"#),
            "agent\tfolder\ndays\tfolder\n"
        );
        for denied in [
            r#"{"path":".env"}"#,
            r#"{"path":"days/id_rsa"}"#,
            r#"{"path":".pile/threads/x.jsonl"}"#,
        ] {
            assert!(
                tools.call("read_file", denied).ends_with("is private"),
                "{denied}"
            );
        }
        assert!(
            tools
                .call("read_file", r#"{"path":"../../etc/passwd"}"#)
                .starts_with("error")
        );
        assert!(
            tools
                .call("read_file", r#"{"path":"/etc/hosts"}"#)
                .ends_with("outside the pile")
        );
        std::os::unix::fs::symlink("/etc", dir.path().join("days/etc")).unwrap();
        assert!(
            tools
                .call("read_file", r#"{"path":"days/etc/hosts"}"#)
                .ends_with("outside the pile")
        );
    }

    #[test]
    fn the_open_buffer_wins_over_the_disk() {
        let dir = pile();
        let page = dir.path().join("days/2026-10-09.md");
        let tools = Tools::new(dir.path()).with_open(&page, "typed but not saved\n".into());
        assert_eq!(
            tools.call("read_file", r#"{"path":"days/2026-10-09.md"}"#),
            "1\ttyped but not saved\n"
        );
        assert_eq!(
            tools.call("search", r#"{"query":"unsaved"}"#),
            "no lines contain \"unsaved\""
        );
        assert!(
            tools
                .call("search", r#"{"query":"not saved"}"#)
                .starts_with("days/2026-10-09.md:1:")
        );
    }

    #[test]
    fn a_thread_about_a_file_outside_the_pile_can_read_that_file_only() {
        let dir = pile();
        let elsewhere = tempfile::tempdir().unwrap();
        let readme = elsewhere.path().join("README.md");
        fs::write(&readme, "on disk").unwrap();
        fs::write(elsewhere.path().join("secret.md"), "no").unwrap();
        let tools = Tools::new(dir.path()).with_open(&readme, "on screen".into());
        let path = readme.canonicalize().unwrap();
        let args = |p: &Path| json!({"path": p}).to_string();
        assert_eq!(tools.call("read_file", &args(&path)), "1\ton screen\n");
        let sibling = path.with_file_name("secret.md");
        assert!(
            tools
                .call("read_file", &args(&sibling))
                .ends_with("outside the pile")
        );
    }

    #[test]
    fn skills_are_indexed_and_read() {
        let dir = pile();
        assert_eq!(
            skill_index(dir.path()),
            [("weekly".to_owned(), "Summarise a week".to_owned())]
        );
        let tools = Tools::new(dir.path());
        let skill = tools.call("read_skill", r#"{"name":"weekly"}"#);
        assert!(
            skill.contains("Read seven days.")
                && skill.ends_with("agent/skills/weekly/template.md")
        );
        assert!(
            tools
                .call("read_skill", r#"{"name":"../weekly"}"#)
                .starts_with("error")
        );
    }

    /// No tool but `note_feedback`, under any arguments, changes a byte in the pile.
    #[test]
    fn read_tools_never_change_the_pile() {
        let dir = pile();
        let page = dir.path().join("days/2026-10-09.md");
        let tools = Tools::new(dir.path()).with_open(&page, "buffer".into());
        let before = snapshot(dir.path());
        let paths = [
            "",
            "days",
            "days/2026-10-09.md",
            ".env",
            ".pile",
            "../",
            "/tmp",
            "missing",
            "agent/skills",
        ];
        for def in Tools::definitions() {
            let name = def["function"]["name"].as_str().unwrap();
            if name == "note_feedback" {
                continue;
            }
            for path in paths {
                for args in [
                    json!({"path": path, "query": "a", "name": path, "start_line": 0, "end_line": 99}),
                    json!({"path": path}),
                    json!({}),
                ] {
                    tools.call(name, &args.to_string());
                }
            }
            tools.call(name, "not json");
        }
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn feedback_is_appended_with_the_time_topic_and_page() {
        let dir = pile();
        let page = dir.path().join("days/2026-10-09.md");
        let tools = Tools::new(dir.path()).with_open(&page, String::new());
        let at: jiff::Zoned = "2026-10-09T14:32:00+05:30[Asia/Kolkata]".parse().unwrap();
        assert_eq!(
            tools
                .note_feedback("The caret is too thin.", Some("caret"), &at)
                .unwrap(),
            "Noted in agent/feedback.md."
        );
        tools.note_feedback("Saving felt slow.", None, &at).unwrap();
        // Your edits stay: later entries are only ever appended.
        let path = dir.path().join(FEEDBACK);
        let edited = fs::read_to_string(&path)
            .unwrap()
            .replace("too thin", "too thin!!");
        fs::write(&path, &edited).unwrap();
        tools.note_feedback("third", Some(" "), &at).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# Feedback\n\nWhat you told pile's agent about pile while using it. Newest last; edit freely.\n\
             \n## 2026-10-09 14:32 · caret\nThe caret is too thin!!. (said while in days/2026-10-09.md)\n\
             \n## 2026-10-09 14:32\nSaving felt slow. (said while in days/2026-10-09.md)\n\
             \n## 2026-10-09 14:32\nthird (said while in days/2026-10-09.md)\n"
        );
    }

    #[test]
    fn the_manual_lists_its_sections_and_reads_one() {
        let dir = pile();
        let section = |id: &str, title: &str, markdown: &str| ManualSection {
            id: id.into(),
            title: title.into(),
            markdown: markdown.into(),
        };
        let manual = Manual {
            sections: vec![
                section("saving", "Saving and history", "There's no Save command."),
                section("keys", "Keys", "| What | Keys |"),
            ],
        };
        let tools = Tools::new(dir.path()).with_manual(Arc::new(manual));
        assert_eq!(
            tools.call("manual", "{}"),
            "The manual's sections, as id: title. Read one by its id.\n\nsaving: Saving and history\nkeys: Keys"
        );
        assert_eq!(
            tools.call("manual", r#"{"section":"saving"}"#),
            "# Saving and history\n\nThere's no Save command."
        );
        assert_eq!(
            tools.call("manual", r#"{"section":"saving and history"}"#),
            "# Saving and history\n\nThere's no Save command."
        );
        assert_eq!(
            tools.call("manual", r#"{"section":"sync"}"#),
            "error: there's no section sync; the sections are saving, keys"
        );
        assert_eq!(
            Tools::new(dir.path()).call("manual", "{}"),
            "error: the manual isn't available here"
        );
    }
}
