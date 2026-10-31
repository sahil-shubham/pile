//! What Send Feedback's "Include diagnostics" attaches, as the plain text the window shows before
//! anything goes: pile's version and build, the system and device, the parser faults pile noted
//! (`.pile/faults/`), crash reports for pile (`~/Library/Logs/DiagnosticReports`, on the Mac), and
//! the end of pile's own log (`super::log_path`).
//!
//! None of a page's text goes in. A fault keeps the text it couldn't parse (to make a test of
//! it); here it's only counted. Quoted parts of a line (a panic quotes the string it was slicing)
//! become `…`. Names of notes and folders, and anything ending in `.md`, become ‹a note› unless
//! the writer includes names. The home folder is written `~`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

/// How many of the log's last lines go in.
pub const LOG_LINES: usize = 200;
/// What counts as recent for faults and crash reports.
const RECENT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MOST_FAULTS: usize = 5;
const MOST_CRASHES: usize = 3;
/// The crashed thread's frames shown, from the top.
const FRAMES: usize = 30;
/// What a note's name, or a path to one, shows as while names aren't included.
pub const A_NOTE: &str = "‹a note›";
/// Stands in for a name while a line is scrubbed, so a shorter name can't match inside what
/// replaced a longer one: a private-use character no name has.
const HOLE: char = '\u{E000}';
/// Not taken as anyone's note: pile's own folders, and its name, which its log lines start with.
const NOT_NAMES: &[&str] = &["days", "agent", "skills", "threads", "assets", "pile"];
/// How a crash report's system note starts: free text, so names go from it.
const CRASH_NOTE: &str = "Note: ";
/// The endings of files that are notes, for a path in a line that names no note in the pile now
/// (one moved or deleted since).
const NOTE_ENDINGS: &[&str] = &[".md", ".markdown", ".txt"];

/// pile and what it runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System {
    pub version: String,
    /// The commit it was built from, when its bundle says (`scripts/bundle.sh`, `scripts/ios.sh`).
    pub commit: Option<String>,
    /// "macOS Version 27.0.1 (Build 26A434)".
    pub os: String,
    /// "Mac16,12", "iPhone14,5".
    pub device: String,
}

/// Where diagnostics come from outside the pile.
#[derive(Clone, Debug)]
pub struct Sources {
    pub system: System,
    /// pile's own log; the one before it (`super::OLD_LOG`) sits beside it.
    pub log: Option<PathBuf>,
    /// Where macOS keeps crash reports. None on the iPhone, whose apps can't read them.
    pub crash_reports: Option<PathBuf>,
    /// The home folder, written `~`.
    pub home: Option<PathBuf>,
}

/// Everything read, before it's written out with or without names.
pub struct Gathered {
    system: System,
    faults: Vec<Fault>,
    crashes: Vec<Crash>,
    log: Vec<String>,
    log_place: Option<String>,
    crash_place: Option<String>,
    scrub: Scrub,
}

struct Fault {
    file: String,
    /// The page, relative to the pile when it's in it; None when it wasn't saved yet.
    page: Option<String>,
    message: Vec<String>,
    /// Bytes of page text the fault kept; None when the file isn't in the form pile writes.
    kept: Option<usize>,
}

struct Crash {
    file: String,
    lines: Vec<String>,
}

/// Reads the diagnostics for the pile at `root`, as of `now`. For a background thread: it walks
/// the pile for its names and reads files.
pub fn gather(root: &Path, sources: &Sources, now: SystemTime) -> Gathered {
    let names = note_names(root);
    let scrub = Scrub::new(sources.home.as_deref(), names);
    let faults = recent(&root.join(".pile").join("faults"), now, |name| name.ends_with(".md"))
        .into_iter()
        .take(MOST_FAULTS)
        .map(|(path, file)| read_fault(root, &path, file))
        .collect();
    let crashes = sources
        .crash_reports
        .as_deref()
        .map(|dir| {
            let mut found = recent(dir, now, is_pile_report);
            found.extend(recent(&dir.join("Retired"), now, is_pile_report));
            found.sort_by(|a, b| b.1.cmp(&a.1));
            found
                .into_iter()
                .take(MOST_CRASHES)
                .map(|(path, file)| Crash {
                    lines: fs::read_to_string(&path)
                        .ok()
                        .and_then(|text| crash_summary(&text))
                        .unwrap_or_else(|| vec!["Not a crash report pile can read.".into()]),
                    file,
                })
                .collect()
        })
        .unwrap_or_default();
    let log = sources.log.as_deref().map(read_log).unwrap_or_default();
    Gathered {
        system: sources.system.clone(),
        faults,
        crashes,
        log,
        log_place: sources.log.as_deref().map(|p| scrub.home(&p.display().to_string())),
        crash_place: sources
            .crash_reports
            .as_deref()
            .map(|p| scrub.home(&p.display().to_string())),
        scrub,
    }
}

impl Gathered {
    /// The text that's attached, with names of notes or without.
    pub fn text(&self, names: bool) -> String {
        let mut out = String::new();
        let system = &self.system;
        match &system.commit {
            Some(commit) => out.push_str(&format!("pile {} ({commit})\n", system.version)),
            None => out.push_str(&format!("pile {} (not a bundled build)\n", system.version)),
        }
        out.push_str(&format!("{}, {}\n", system.os, system.device));

        out.push_str("\nParts of pages pile couldn't read as Markdown (.pile/faults), the last 30 days:");
        if self.faults.is_empty() {
            out.push_str(" none\n");
        } else {
            out.push('\n');
            for fault in &self.faults {
                out.push_str(&format!("  {}\n", fault.file));
                for line in &fault.message {
                    out.push_str(&format!("    {}\n", self.scrub.line(line, names)));
                }
                let page = match (&fault.page, names) {
                    (None, _) => "a page not yet saved".to_owned(),
                    (Some(_), false) => A_NOTE.to_owned(),
                    (Some(page), true) => self.scrub.line(page, true),
                };
                out.push_str(&format!("    Page: {page}\n"));
                match fault.kept {
                    Some(bytes) => out.push_str(&format!(
                        "    The page's text it kept ({bytes} bytes) is left out.\n"
                    )),
                    None => out.push_str("    Not in the form pile writes; the rest is left out.\n"),
                }
            }
        }

        if let Some(place) = &self.crash_place {
            out.push_str(&format!("\nCrash reports for pile ({place}), the last 30 days:"));
            if self.crashes.is_empty() {
                out.push_str(" none\n");
            } else {
                out.push('\n');
                for crash in &self.crashes {
                    out.push_str(&format!("  {}\n", crash.file));
                    // A system's note on the crash is free text; the rest is pile's own
                    // (the build, the exception, its functions' names).
                    for line in &crash.lines {
                        let free = line.starts_with(CRASH_NOTE);
                        out.push_str(&format!("    {}\n", self.scrub.line(line, names || !free)));
                    }
                }
            }
        }

        if let Some(place) = &self.log_place {
            out.push_str(&format!("\npile's log ({place}), its last {LOG_LINES} lines:"));
            if self.log.is_empty() {
                out.push_str(" empty\n");
            } else {
                out.push('\n');
                for line in &self.log {
                    out.push_str(&format!("  {}\n", self.scrub.line(line, names)));
                }
            }
        }
        out
    }
}

/// The files in `dir` whose names `wanted` takes, changed within `RECENT` of `now`, newest
/// first, with their names.
fn recent(dir: &Path, now: SystemTime, wanted: impl Fn(&str) -> bool) -> Vec<(PathBuf, String)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, PathBuf, String)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !wanted(&name) {
                return None;
            }
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            let modified = meta.modified().ok()?;
            let age = now.duration_since(modified).unwrap_or_default();
            (age <= RECENT).then_some((modified, entry.path(), name))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
    found.into_iter().map(|(_, path, name)| (path, name)).collect()
}

/// macOS names a crash report after the process: `pile-2026-10-30-101010.ips`.
fn is_pile_report(name: &str) -> bool {
    name.ends_with(".ips") && (name.starts_with("pile-") || name.starts_with("pile_"))
}

/// A fault as `Pad::record_fault` writes it: `# Parser fault`, `Page: …`, the message, then the
/// text it couldn't parse in a fenced block.
fn read_fault(root: &Path, path: &Path, file: String) -> Fault {
    let parsed = fs::read_to_string(path).ok().and_then(|text| {
        let rest = text.strip_prefix("# Parser fault\n\nPage: ")?;
        let (page, rest) = rest.split_once("\n\n")?;
        let (message, code) = rest.split_once("\n\n````text\n")?;
        let kept = code.strip_suffix("\n````\n").unwrap_or(code).len();
        Some((page.to_owned(), message.to_owned(), kept))
    });
    match parsed {
        Some((page, message, kept)) => Fault {
            file,
            page: (!page.is_empty()).then(|| {
                Path::new(&page)
                    .strip_prefix(root)
                    .map(|p| p.display().to_string())
                    .unwrap_or(page)
            }),
            message: message.lines().map(str::to_owned).collect(),
            kept: Some(kept),
        },
        None => Fault { file, page: None, message: Vec::new(), kept: None },
    }
}

/// The end of pile's log: the one before it, then it, the last `LOG_LINES` lines.
fn read_log(path: &Path) -> Vec<String> {
    let old = path.with_file_name(super::OLD_LOG);
    let mut lines: Vec<String> = Vec::new();
    for file in [old.as_path(), path] {
        if let Ok(bytes) = fs::read(file) {
            lines.extend(String::from_utf8_lossy(&bytes).lines().map(str::to_owned));
        }
    }
    let skip = lines.len().saturating_sub(LOG_LINES);
    lines.split_off(skip)
}

/// A crash report (`.ips`: a line of JSON about it, then the report as JSON) cut to what says
/// where pile crashed: when, which build, the exception, the system's note on it, the crashed
/// thread's frames, and pile's binary's UUID to symbolicate them with.
fn crash_summary(text: &str) -> Option<Vec<String>> {
    let (header, body) = text.split_once('\n')?;
    let header: Value = serde_json::from_str(header).ok()?;
    let body: Value = serde_json::from_str(body).ok()?;
    let s = |v: &Value| v.as_str().map(str::to_owned);
    let mut lines = Vec::new();
    if let Some(at) = s(&header["timestamp"]) {
        lines.push(format!("When: {at}"));
    }
    if let (Some(version), build) = (s(&header["app_version"]), s(&header["build_version"])) {
        lines.push(match build {
            Some(build) => format!("pile {version} ({build})"),
            None => format!("pile {version}"),
        });
    }
    let exception = &body["exception"];
    let what: Vec<String> = ["type", "signal", "subtype"]
        .iter()
        .filter_map(|k| s(&exception[*k]))
        .collect();
    if !what.is_empty() {
        lines.push(format!("Exception: {}", what.join(" ")));
    }
    if let Some(indicator) = s(&body["termination"]["indicator"]) {
        lines.push(format!("Termination: {indicator}"));
    }
    // "Application Specific Information": what a library said as it gave up.
    if let Some(asi) = body["asi"].as_object() {
        for said in asi.values().filter_map(Value::as_array).flatten().filter_map(Value::as_str) {
            lines.push(format!("{CRASH_NOTE}{said}"));
        }
    }
    let images = body["usedImages"].as_array();
    let image_name = |i: &Value| {
        i.as_u64()
            .and_then(|i| images?.get(i as usize))
            .and_then(|image| image["name"].as_str())
            .unwrap_or("?")
            .to_owned()
    };
    let crashed = body["faultingThread"].as_u64().unwrap_or(0);
    if let Some(frames) = body["threads"]
        .get(crashed as usize)
        .and_then(|t| t["frames"].as_array())
    {
        lines.push(format!("Thread {crashed} crashed:"));
        for (n, frame) in frames.iter().take(FRAMES).enumerate() {
            let image = image_name(&frame["imageIndex"]);
            lines.push(match (s(&frame["symbol"]), frame["symbolLocation"].as_u64()) {
                (Some(symbol), Some(at)) => format!("{n:>2} {image} {symbol} + {at}"),
                (Some(symbol), None) => format!("{n:>2} {image} {symbol}"),
                _ => format!(
                    "{n:>2} {image} + 0x{:x}",
                    frame["imageOffset"].as_u64().unwrap_or(0)
                ),
            });
        }
    }
    if let Some(pile) = images
        .into_iter()
        .flatten()
        .find(|image| image["name"].as_str() == Some("pile"))
    {
        lines.push(format!(
            "pile's binary: {} at 0x{:x}",
            pile["uuid"].as_str().unwrap_or("?"),
            pile["base"].as_u64().unwrap_or(0)
        ));
    }
    Some(lines)
}

/// Every name in the pile a line could carry: each note's path, its file name with and without
/// its ending, and its folders', but `NOT_NAMES` and names under three characters.
fn note_names(root: &Path) -> Vec<String> {
    let (files, _) = pile_core::files::walk_all(root);
    let mut names: Vec<String> = Vec::new();
    for file in files {
        names.push(file.display().to_string());
        let parts: Vec<_> = file.components().collect();
        for (i, part) in parts.iter().enumerate() {
            let part = part.as_os_str().to_string_lossy();
            names.push(part.to_string());
            if i + 1 == parts.len()
                && let Some(stem) = Path::new(part.as_ref()).file_stem()
            {
                names.push(stem.to_string_lossy().into_owned());
            }
        }
    }
    names.retain(|n| n.chars().count() >= 3 && !NOT_NAMES.contains(&n.as_str()));
    names.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    names.dedup();
    names
}

/// Takes what could be someone's writing out of a line.
struct Scrub {
    home: Option<String>,
    /// Longest first, so a name inside a longer one never splits it.
    names: Vec<String>,
}

impl Scrub {
    fn new(home: Option<&Path>, names: Vec<String>) -> Self {
        let home = home
            .map(|h| h.display().to_string())
            .filter(|h| h.len() > 1);
        Scrub { home, names }
    }

    fn home(&self, text: &str) -> String {
        match &self.home {
            Some(home) => text.replace(home.as_str(), "~"),
            None => text.to_owned(),
        }
    }

    /// `line` as it's sent: the home folder as `~`, quoted parts as `…`, and without `names`, a
    /// note's name or path as ‹a note›.
    fn line(&self, line: &str, names: bool) -> String {
        let line = unquote(&self.home(line));
        if names {
            return line;
        }
        let mut line = line;
        for name in &self.names {
            line = replace_word(&line, name);
        }
        note_paths_out(&line).replace(HOLE, A_NOTE)
    }
}

/// Quoted parts of `line` as `…`: between backticks, double quotes and single quotes (an
/// apostrophe between letters isn't one). An unclosed backtick or double quote runs to the end.
fn unquote(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        let close = match open {
            '`' => Some('`'),
            '"' => Some('"'),
            '“' => Some('”'),
            '\'' | '‘' if i == 0 || !chars[i - 1].is_alphanumeric() => {
                Some(if open == '\'' { '\'' } else { '’' })
            }
            _ => None,
        };
        let Some(close) = close else {
            out.push(open);
            i += 1;
            continue;
        };
        let single = matches!(open, '\'' | '‘');
        let end = (i + 1..chars.len()).find(|&j| {
            chars[j] == close && (!single || chars.get(j + 1).is_none_or(|c| !c.is_alphanumeric()))
        });
        match end {
            Some(j) => {
                out.push(open);
                out.push('…');
                out.push(close);
                i = j + 1;
            }
            None if !single => {
                out.push(open);
                out.push('…');
                break;
            }
            None => {
                out.push(open);
                i += 1;
            }
        }
    }
    out
}

/// `name` in `line` as a whole word (nothing alphanumeric touching it) replaced by `HOLE`.
fn replace_word(line: &str, name: &str) -> String {
    if name.is_empty() || !line.contains(name) {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len());
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = line[from..].find(name) {
        let at = from + found;
        let end = at + name.len();
        let before = line[..at].chars().next_back();
        let after = line[end..].chars().next();
        if before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphanumeric()) {
            out.push_str(&line[copied..at]);
            out.push(HOLE);
            copied = end;
            from = end;
        } else {
            from = at + line[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&line[copied..]);
    out
}

/// Words that are paths to notes (ending `.md`, say), as `HOLE`, quotes and brackets kept.
fn note_paths_out(line: &str) -> String {
    let edge = |c: char| "\"'`()[]{}<>,;:".contains(c);
    line.split_inclusive(char::is_whitespace)
        .map(|word| {
            let body = word.trim_end_matches(char::is_whitespace);
            let space = &word[body.len()..];
            let core = body.trim_matches(edge);
            let lower = core.to_lowercase();
            if !core.is_empty() && NOTE_ENDINGS.iter().any(|e| lower.ends_with(e) && lower.len() > e.len()) {
                let start = body.find(core).unwrap_or(0);
                format!("{}{HOLE}{}{space}", &body[..start], &body[start + core.len()..])
            } else {
                word.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrub(names: &[&str]) -> Scrub {
        Scrub::new(
            Some(Path::new("/Users/someone")),
            names.iter().map(|n| n.to_string()).collect(),
        )
    }

    #[test]
    fn a_panic_quoting_a_page_keeps_none_of_its_words() {
        let line = "thread 'main' panicked at src/x.rs:9:5: byte index 3 is not a char boundary; \
                    it is inside 'é' (bytes 2..4) of `the plum tree's secret`";
        let out = scrub(&[]).line(line, true);
        assert!(!out.contains("plum"), "{out}");
        assert!(out.contains("byte index 3 is not a char boundary"), "{out}");
        assert!(out.contains("of `…`"), "{out}");
        // Apostrophes between letters aren't quotes.
        assert_eq!(scrub(&[]).line("couldn't save: it's gone", true), "couldn't save: it's gone");
        assert_eq!(scrub(&[]).line("error: \"half a quote", true), "error: \"…");
    }

    #[test]
    fn names_of_notes_go_unless_asked_for_and_home_is_always_tilde() {
        let s = scrub(&["Plans/Garden.md", "Garden.md", "Garden", "Plans"]);
        let line = "pile: couldn't save /Users/someone/Pile/Plans/Garden.md: disk full";
        assert_eq!(s.line(line, false), "pile: couldn't save ~/Pile/‹a note›: disk full");
        assert_eq!(s.line(line, true), "pile: couldn't save ~/Pile/Plans/Garden.md: disk full");
        // A name inside a word isn't that name; a note no longer in the pile goes by its ending.
        assert_eq!(s.line("Gardening is fine", false), "Gardening is fine");
        assert_eq!(s.line("lost (Old Notes/idea.md),", false), "lost (Old ‹a note›),");
    }

    #[test]
    fn a_crash_report_keeps_where_pile_crashed() {
        let header = r#"{"app_name":"pile","timestamp":"2026-10-30 10:10:10.00 +0530","app_version":"0.0.1","build_version":"fac957b"}"#;
        let body = r#"{"exception":{"type":"EXC_CRASH","signal":"SIGABRT"},"termination":{"indicator":"Abort trap: 6"},
            "asi":{"libsystem_c.dylib":["abort() called"]},"faultingThread":1,
            "threads":[{"frames":[]},{"frames":[{"imageIndex":0,"imageOffset":4096,"symbol":"pile::pad::Pad::render","symbolLocation":12},{"imageIndex":1,"imageOffset":255}]}],
            "usedImages":[{"name":"pile","uuid":"ABC","base":4294967296},{"name":"libsystem_c.dylib"}]}"#;
        let lines = crash_summary(&format!("{header}\n{body}")).unwrap();
        assert_eq!(
            lines,
            [
                "When: 2026-10-30 10:10:10.00 +0530",
                "pile 0.0.1 (fac957b)",
                "Exception: EXC_CRASH SIGABRT",
                "Termination: Abort trap: 6",
                "Note: abort() called",
                "Thread 1 crashed:",
                " 0 pile pile::pad::Pad::render + 12",
                " 1 libsystem_c.dylib + 0xff",
                "pile's binary: ABC at 0x100000000",
            ]
        );
    }
}
