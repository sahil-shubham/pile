//! Writing sessions (`docs/research/editor-core/writing-sessions.md`): a person writing a page, replayed key by key
//! through the real keymap and text system, under pile's configuration (`EnterMode::Line`: Enter writes one line
//! break) and the same page with `EnterMode::Paragraph` (Enter starts a paragraph, Typora's). After every key the
//! run checks what a writer relies on without thinking about it:
//!
//! - **echo**: a printable character just typed shows, as itself, at the caret;
//! - **locality**: a line the key didn't write in keeps its kind, size, indentation and gutter, unless changing it is
//!   what the key is for (Tab, ⇧Tab and Enter in a list; ⌘ keys; toggling a task), or the line being typed
//!   commits (I4′: a key that moves the caret off the provisional line, or Enter on it, lets the page read its
//!   markup: the paragraph above an underline, the lines below a fence);
//! - **stability**: the caret's line stays where it is on screen while the caret stays on it (its own row may grow
//!   or wrap);
//! - **undo symmetry**: Backspace right after a typed character gives back the bytes and the display before it.
//!
//! The run records every violation instead of stopping at the first, then compares the page's bytes with what the
//! writer expected. A session is a file in `tests/sessions/`:
//!
//! ```text
//! title: what the writer is doing
//! setups: line paragraph         (which configurations it runs under; `both` in a field means the two)
//! start: "text already there"    (optional; the caret at its end)
//! vim: normal                    (optional; the keys go to pile's Vim first, from Normal mode, as the pad
//!                                 sends them: what it doesn't take is typed or pressed as usual)
//! expect line: "bytes a writer expects"       (Rust string escapes)
//! unsure line: why the expectation is open    (the bytes are reported, not checked)
//! allow both: <violation signature> // why it is the design
//! known line: <violation signature> // the clear bug, and the session whose ignored test tracks it
//! ---
//! the keys, for every setup (`--- line` or `--- paragraph` starts keys for one setup only): text is typed as is,
//! line breaks in the script are ignored, `//` lines are comments;
//! <enter> <s-enter> <bs> <del> <tab> <s-tab> <left> <right> <up> <down> <sp> (a space) <lt> (a `<`),
//! any keystroke such as <cmd-b> <cmd-left> <alt-bs> <ctrl-x>, <pause> (three seconds),
//! <paste:text with \n escapes>, <click:text> (a click right after the first `text`), <click-box> (the caret
//! line's checkbox)
//! ```
//!
//! A violation's signature is its check, its key and the line it concerns (`echo # line="#"`). An `allow` names
//! one that is the design (a list marker's space turning into the bullet); a `known` one is a clear bug that a
//! focused session tracks with its test `#[ignore = "writing-sessions: …"]`, the writer's expectation in place.
//! Either one that no longer happens fails the session, so the lists stay true: fixing a bug means deleting its
//! `known` lines and the focused test's `ignore`.
//!
//! `cargo test -p pile-editor --lib writing_sessions_report -- --ignored` writes every violation, with the display
//! and bytes before and after, to `target/sessions/report.md` (and `report.json`); `SESSION=quote` runs the
//! sessions whose name holds `quote`.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Keystroke, Modifiers, point, px};
use pile_markdown::decoration::{LineKind, LineStyle};
use pile_markdown::{Assoc, ChangeSet, Config, EnterMode, HistoryConfig, ManualClock};

use super::Harness;
use crate::conceal::Bias;
use crate::editor::EditorEvent;
use crate::layout::Gutter;
use crate::style::EditorStyle;

const WIDTH: f32 = 700.;
/// Tall enough that every session's page is laid out whole and never scrolls.
const HEIGHT: f32 = 3000.;
/// Between two keys: a steady typist.
const KEY_MS: u64 = 150;
const PAUSE_MS: u64 = 3000;

// --- Sessions. ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setup {
    /// pile's page (`pile::pad::page_config`): Enter writes one line break, history kept deep.
    Line,
    /// pile's page with `EnterMode::Paragraph` (Enter starts a new paragraph, Typora's), the other Enter a host
    /// can choose.
    Paragraph,
}

impl Setup {
    fn name(self) -> &'static str {
        match self {
            Setup::Line => "line",
            Setup::Paragraph => "paragraph",
        }
    }

    fn parse(s: &str) -> Vec<Setup> {
        match s {
            "line" => vec![Setup::Line],
            "paragraph" => vec![Setup::Paragraph],
            "both" => vec![Setup::Line, Setup::Paragraph],
            _ => panic!("unknown setup {s:?}"),
        }
    }

    fn config(self, clock: Arc<ManualClock>) -> Config {
        Config {
            clock,
            enter: match self {
                Setup::Line => EnterMode::Line,
                Setup::Paragraph => EnterMode::Paragraph,
            },
            history: HistoryConfig { min_depth: 10_000, ..HistoryConfig::default() },
            ..Config::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Char(char),
    /// A keystroke as GPUI parses it (`shift-tab`, `cmd-b`).
    Key(String),
    Paste(String),
    Pause,
    ClickBox,
    /// A click right after the first occurrence of the text.
    Click(String),
}

impl Step {
    fn label(&self) -> String {
        match self {
            Step::Char(' ') => "<sp>".into(),
            Step::Char(c) => c.to_string(),
            Step::Key(k) => format!("<{k}>"),
            Step::Paste(t) => format!("<paste:{}>", t.escape_default()),
            Step::Pause => "<pause>".into(),
            Step::ClickBox => "<click-box>".into(),
            Step::Click(t) => format!("<click:{t}>"),
        }
    }
}

#[derive(Clone, Debug)]
enum Expect {
    Bytes(String),
    Unsure(String),
}

/// A violation the session expects: the design (`allow`), or a clear bug another session's ignored test tracks
/// (`known`). One that no longer happens fails the session, so the lists stay true.
#[derive(Clone, Debug)]
struct Allow {
    setup: Setup,
    signature: String,
    why: String,
    bug: bool,
}

impl Allow {
    fn label(&self) -> String {
        format!("{}: {}", if self.bug { "known bug" } else { "allowed" }, self.why)
    }
}

#[derive(Clone, Debug)]
struct Session {
    name: String,
    title: String,
    setups: Vec<Setup>,
    start: String,
    expect: Vec<(Setup, Expect)>,
    allow: Vec<Allow>,
    /// The keys under each setup.
    steps: Vec<(Setup, Vec<Step>)>,
    /// The keys go to pile's Vim first, starting in Normal mode (`vim: normal`).
    vim: bool,
}

fn sessions_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sessions")
}

/// The session files, by name (the file stem), in order.
fn session_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(sessions_dir())
        .expect("tests/sessions")
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "session").then(|| path.file_stem()?.to_str().map(str::to_string))?
        })
        .collect();
    names.sort();
    names
}

/// A Rust string literal's body: `\n`, `\t`, `\\`, `\"`.
fn unescape(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or_else(|| panic!("not a quoted string: {s}"));
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            other => panic!("unknown escape \\{other:?} in {s}"),
        }
    }
    out
}

fn parse_script(script: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for line in script.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if c == '<'
                && let Some(end) = rest.find('>')
            {
                let token = &rest[1..end];
                rest = &rest[end + 1..];
                steps.push(match token {
                    "lt" => Step::Char('<'),
                    "sp" => Step::Char(' '),
                    "pause" => Step::Pause,
                    "click-box" => Step::ClickBox,
                    "bs" => Step::Key("backspace".into()),
                    "del" => Step::Key("delete".into()),
                    t if t.starts_with("paste:") => Step::Paste(unescape(&format!("\"{}\"", &t[6..]))),
                    t if t.starts_with("click:") => Step::Click(unescape(&format!("\"{}\"", &t[6..]))),
                    t => {
                        let key = t.strip_prefix("s-").map_or_else(|| t.to_string(), |k| format!("shift-{k}"));
                        let key = key.replace("-bs", "-backspace");
                        Keystroke::parse(&key).unwrap_or_else(|_| panic!("unknown key <{t}>"));
                        Step::Key(key)
                    }
                });
                continue;
            }
            steps.push(Step::Char(c));
            rest = &rest[c.len_utf8()..];
        }
    }
    steps
}

fn load(name: &str) -> Session {
    let path = sessions_dir().join(format!("{name}.session"));
    let file = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let at = file.find("\n---").unwrap_or_else(|| panic!("{name}: no `---` before the keys"));
    let (head, keys) = file.split_at(at + 1);
    let mut session = Session {
        name: name.to_string(),
        title: String::new(),
        setups: Vec::new(),
        start: String::new(),
        expect: Vec::new(),
        allow: Vec::new(),
        steps: Vec::new(),
        vim: false,
    };
    // A line `---` starts the keys for every setup, `--- line` the keys for one.
    let mut sections: Vec<(Option<Vec<Setup>>, String)> = Vec::new();
    for line in keys.lines() {
        let header = match line {
            "---" => Some(None),
            _ => line.strip_prefix("--- ").filter(|s| matches!(*s, "line" | "paragraph" | "both")).map(|s| Some(Setup::parse(s))),
        };
        match header {
            Some(setups) => sections.push((setups, String::new())),
            None => {
                let (_, script) = sections.last_mut().expect("a section");
                script.push_str(line);
                script.push('\n');
            }
        }
    }
    for line in head.lines().filter(|l| !l.trim().is_empty()) {
        let (key, value) = line.split_once(':').unwrap_or_else(|| panic!("{name}: {line:?}"));
        let mut words = key.split_whitespace();
        let (field, setup) = (words.next().unwrap(), words.next());
        let setups = || Setup::parse(setup.unwrap_or_else(|| panic!("{name}: `{field}` needs a setup")));
        match field {
            "title" => session.title = value.trim().to_string(),
            "setups" => session.setups = value.split_whitespace().flat_map(Setup::parse).collect(),
            "start" => session.start = unescape(value),
            "vim" => {
                assert_eq!(value.trim(), "normal", "{name}: `vim:` starts in Normal mode");
                session.vim = true;
            }
            "expect" => session.expect.extend(setups().into_iter().map(|s| (s, Expect::Bytes(unescape(value))))),
            "unsure" => session.expect.extend(setups().into_iter().map(|s| (s, Expect::Unsure(value.trim().to_string())))),
            "allow" | "known" => {
                let (signature, why) = value.split_once(" // ").unwrap_or_else(|| panic!("{name}: `{field}` needs ` // why`"));
                let bug = field == "known";
                session.allow.extend(setups().into_iter().map(|s| Allow { setup: s, signature: signature.trim().to_string(), why: why.trim().to_string(), bug }));
            }
            _ => panic!("{name}: unknown field {field:?}"),
        }
    }
    for &setup in &session.setups {
        assert!(session.expect.iter().any(|(s, _)| *s == setup), "{name}: no expectation for {}", setup.name());
        let script: String = sections.iter().filter(|(s, _)| s.as_ref().is_none_or(|s| s.contains(&setup))).map(|(_, k)| k.as_str()).collect();
        session.steps.push((setup, parse_script(&script)));
    }
    session
}

impl Session {
    fn steps(&self, setup: Setup) -> &[Step] {
        &self.steps.iter().find(|(s, _)| *s == setup).expect("steps for each setup").1
    }

    /// What the writer expects under `setup`; an `unsure` wins over an `expect`.
    fn expectation(&self, setup: Setup) -> &Expect {
        let mine = || self.expect.iter().filter(move |(s, _)| *s == setup).map(|(_, e)| e);
        mine().find(|e| matches!(e, Expect::Unsure(_))).or_else(|| mine().next()).expect("checked at load")
    }
}

// --- What the page shows. ---

/// One laid-out unit (a source line, in both setups' `LineBreaks::Shown`) as the writer sees it.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    block: usize,
    /// Document offsets of its source, terminator excluded.
    start: usize,
    end: usize,
    src: String,
    style: LineStyle,
    collapsed: bool,
    height: f32,
    /// The caret's height on it: its font's ascent plus descent, which grows with the text size.
    text: f32,
    inset: f32,
    gutter: String,
    shown: String,
    /// Window y of its top.
    top: f32,
}

impl Row {
    fn kind(&self) -> String {
        let kind = match self.style.kind {
            LineKind::Paragraph => "P".to_string(),
            LineKind::Heading(n) => format!("H{n}"),
            LineKind::Item { ordered, task, first } => format!(
                "{}{}{}",
                if ordered { "ol" } else { "ul" },
                match task {
                    Some(true) => "[x]",
                    Some(false) => "[ ]",
                    None => "",
                },
                if first { "" } else { "+" }
            ),
            LineKind::Code { fenced } => (if fenced { "code" } else { "icode" }).to_string(),
            LineKind::Html => "html".into(),
            LineKind::Table => "table".into(),
            LineKind::Rule => "rule".into(),
            LineKind::Frontmatter => "front".into(),
            LineKind::Definitions => "defs".into(),
            LineKind::Blank => "blank".into(),
        };
        let quote = ">".repeat(self.style.quote_depth as usize);
        let depth = if self.style.list_depth > 0 { format!("·{}", self.style.list_depth) } else { String::new() };
        let collapsed = if self.collapsed { "(collapsed)" } else { "" };
        format!("{quote}{kind}{depth}{collapsed}")
    }

    /// What locality compares: the line's kind, size, indentation and gutter (a bullet, a number, a box), not the
    /// number's digits.
    fn look(&self) -> (String, f32, f32, f32, String) {
        let gutter = if self.gutter.starts_with('[') { self.gutter.clone() } else if self.gutter.is_empty() { String::new() } else { "marker".into() };
        (self.kind(), self.height, self.text, self.inset, gutter)
    }
}

#[derive(Clone, Debug)]
struct Shot {
    text: String,
    head: usize,
    rows: Vec<Row>,
    /// The caret's row (index into `rows`) and its display offset there.
    caret: Option<(usize, usize)>,
    /// The line being typed when the page reads it differently from its bytes (I4′, `Syntax::provisional`): its
    /// start.
    provisional: Option<usize>,
}

impl Shot {
    fn caret_row(&self) -> Option<&Row> {
        self.caret.map(|(r, _)| &self.rows[r])
    }

    /// The source line the caret is on: its number and text.
    fn caret_line(&self) -> (usize, &str) {
        let n = self.text[..self.head].matches('\n').count();
        let start = self.text[..self.head].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[self.head..].find('\n').map_or(self.text.len(), |i| self.head + i);
        (n, &self.text[start..end])
    }

    /// The page as the writer sees it: a row per line, kind, gutter and shown text, `‸` at the caret.
    fn render(&self) -> String {
        let mut out = String::new();
        for (i, row) in self.rows.iter().enumerate() {
            let mut shown = row.shown.clone();
            if let Some((r, d)) = self.caret
                && r == i
            {
                shown.insert(d.min(shown.len()), '‸');
            }
            let _ = writeln!(out, "{:<14} {:>4} {:>5.1} │{}{}", row.kind(), row.gutter, row.text, " ".repeat((row.inset / 4.0).round() as usize), shown);
        }
        out
    }
}

fn shot(h: &mut Harness) -> Shot {
    h.read(|ed| {
        let text = ed.text().to_string();
        let main = ed.selection().main();
        let head = main.head();
        let syntax = ed.state().syntax();
        let p = ed.view.placement.expect("placed");
        let mut blocks: Vec<usize> = ed.view.laid.keys().copied().collect();
        blocks.sort_unstable();
        let mut rows = Vec::new();
        let mut caret = None;
        for i in blocks {
            let Some((start, _)) = syntax.block(i) else { continue };
            let layout = &ed.view.laid[&i];
            let block_top = p.origin_y() + ed.view.heights.top_of(i);
            for (k, (plan, slot)) in layout.plan.units.iter().zip(&layout.slots).enumerate() {
                let Some(unit) = slot.unit.as_ref() else { continue };
                let (a, b) = ((start + plan.src.start).min(text.len()), (start + plan.src.end).min(text.len()));
                let shown = match &unit.row {
                    Some(row) => row.cells.iter().map(|c| c.unit.shown_text().unwrap_or("")).collect::<Vec<_>>().join("│"),
                    None => unit.shown_text().unwrap_or("").to_string(),
                };
                let gutter = match &unit.gutter {
                    Some(Gutter::Marker(line)) => line.text.to_string(),
                    Some(Gutter::Bullet { shape, .. }) => shape.glyph().to_string(),
                    Some(Gutter::Checkbox { checked, .. }) => (if *checked { "[x]" } else { "[ ]" }).to_string(),
                    None => String::new(),
                };
                let is_tail = layout.plan.virtual_tail && k + 1 == layout.plan.units.len();
                if caret.is_none() && !is_tail && a <= head && head <= b && unit.row.is_none() {
                    caret = Some((rows.len(), unit.display.to_display(head - start - plan.src.start, Bias::Right)));
                }
                rows.push(Row {
                    block: i,
                    start: a,
                    end: b,
                    src: text[a..b].to_string(),
                    style: unit.display.style(),
                    collapsed: plan.collapsed,
                    height: unit.height(),
                    text: unit.text_height,
                    inset: unit.inset,
                    gutter,
                    shown,
                    top: block_top + slot.top,
                });
            }
        }
        // A caret past a block's last unit (the line after a final block) is on the row that holds it.
        if caret.is_none() {
            caret = rows.iter().rposition(|r| r.start <= head && head <= r.end).map(|r| (r, rows[r].shown.len()));
        }
        let provisional = ed.state().syntax().provisional();
        Shot { text, head, rows, caret, provisional }
    })
}

/// Whether the `len` bytes at `pos` show as themselves: `Err` says how they don't.
fn shows(h: &mut Harness, pos: usize, len: usize) -> Result<(), String> {
    h.read(|ed| {
        let syntax = ed.state().syntax();
        let (i, start, _) = syntax.block_at(pos).ok_or("no block")?;
        let layout = ed.view.laid.get(&i).ok_or("not laid out")?;
        let k = layout.plan.unit_at(pos - start);
        let plan = &layout.plan.units[k];
        if plan.collapsed {
            return Err("its line takes no height (collapsed)".to_string());
        }
        let unit = layout.slots[k].unit.as_ref().ok_or("unit not laid out")?;
        let rel = pos - start - plan.src.start;
        let (d0, d1) = (unit.display.to_display(rel, Bias::Right), unit.display.to_display(rel + len, Bias::Left));
        let typed = &ed.text().to_string()[pos..pos + len];
        let shown = unit.display.text.get(d0..d1.max(d0)).unwrap_or("");
        if shown == typed { Ok(()) } else if shown.is_empty() { Err("hidden".to_string()) } else { Err(format!("shows as {shown:?}")) }
    })
}

// --- A run. ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Echo,
    Locality,
    Stability,
    Undo,
}

impl Check {
    fn name(self) -> &'static str {
        match self {
            Check::Echo => "echo",
            Check::Locality => "locality",
            Check::Stability => "stability",
            Check::Undo => "undo",
        }
    }
}

#[derive(Clone, Debug)]
struct Violation {
    step: usize,
    key: String,
    check: Check,
    /// What an `allow` names: the check, the key and the line it concerns, without measurements.
    signature: String,
    detail: String,
    before: Shot,
    after: Shot,
}

struct Run {
    setup: Setup,
    violations: Vec<Violation>,
    text: String,
    /// The page at the end.
    end: Shot,
    /// Each key, with the bytes and the page after it.
    trace: Vec<(String, String, String)>,
}

/// A key a writer presses to restructure: the lines it moves are its purpose.
fn restructures(step: &Step, before: &Shot) -> Restructure {
    match step {
        Step::ClickBox => Restructure::All,
        Step::Key(k) if k.starts_with("cmd-") || k == "ctrl-x" => Restructure::All,
        Step::Key(k) if matches!(k.as_str(), "tab" | "shift-tab" | "enter" | "shift-enter" | "backspace") => {
            match before.caret_row() {
                Some(row) if matches!(row.style.kind, LineKind::Item { .. }) => Restructure::Block(row.block),
                _ => Restructure::None,
            }
        }
        _ => Restructure::None,
    }
}

enum Restructure {
    None,
    Block(usize),
    All,
}

/// The line being typed, read differently from its bytes, committed by a key (I4′): the caret left it, Enter, undo
/// or redo replaced it, or what was typed made the bytes read as shown. Its markup then takes effect in one step,
/// which may restyle the line above it (an underline makes it a heading), its own block, and for an opening fence
/// every line below.
struct Commit {
    /// The committed line's row in the shot before the key.
    row: usize,
    block: usize,
    fence: bool,
}

impl Commit {
    fn covers(&self, r: usize, row: &Row) -> bool {
        r + 1 == self.row || row.block == self.block || (self.fence && r > self.row)
    }
}

fn commits(before: &Shot, after: &Shot, sets: &[ChangeSet]) -> Option<Commit> {
    let line = before.provisional?;
    let mapped = sets.iter().fold(line, |p, s| s.desc().map_pos(p, Assoc::Before));
    if after.provisional == Some(mapped) {
        return None;
    }
    let row = before.rows.iter().position(|r| r.start <= line && line <= r.end)?;
    let end = before.text[line..].find('\n').map_or(before.text.len(), |i| line + i);
    let typed = before.text[line..end].trim_start_matches([' ', '\t', '>', '-', '*', '+']).trim_start();
    Some(Commit { row, block: before.rows[row].block, fence: typed.starts_with("```") || typed.starts_with("~~~") })
}

fn run(session: &Session, setup: Setup) -> Run {
    let clock = ManualClock::new(1_000_000);
    let style = EditorStyle { max_width: None, ..EditorStyle::default() };
    let mut h = Harness::build(&session.start, WIDTH, HEIGHT, style, setup.config(clock.clone()));
    let end = session.start.len();
    h.select(pile_markdown::Selection::cursor(end));
    let changes: Rc<RefCell<Vec<ChangeSet>>> = Rc::default();
    let sink = changes.clone();
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &EditorEvent, _| {
            if let EditorEvent::Changed { changes, .. } = e {
                sink.borrow_mut().push(changes.clone());
            }
        })
        .detach()
    });

    let mut violations = Vec::new();
    let mut trace = Vec::new();
    let mut vim = session.vim.then(VimKeys::default);
    // The shot before the last typed character, for undo symmetry.
    let mut before_typed: Option<Shot> = None;
    for (n, step) in session.steps(setup).iter().enumerate() {
        // The time between keys passes for the editor's timers too (the pointer freeze's tail ends before the next
        // key, as it does for a writer), not only for the history's clock.
        let ms = if *step == Step::Pause { PAUSE_MS } else { KEY_MS };
        clock.advance(ms);
        h.cx.advance_clock(Duration::from_millis(ms));
        h.frame();
        let before = shot(&mut h);
        changes.borrow_mut().clear();
        // A key Vim takes is a command, not typing: no echo, no undo symmetry.
        let took = vim.as_mut().is_some_and(|v| v.press(&mut h, step));
        if !took {
            perform(&mut h, step);
        }
        let typed = matches!(step, Step::Char(_)) && !took;
        let after = shot(&mut h);
        let sets: Vec<ChangeSet> = std::mem::take(&mut *changes.borrow_mut());
        let key = step.label();
        let mut flag = |check: Check, line: &str, detail: String| {
            let signature = format!("{} {key} line={line:?}", check.name());
            violations.push(Violation { step: n, key: key.clone(), check, signature, detail, before: before.clone(), after: after.clone() });
        };

        // Echo.
        if let Step::Char(c) = step
            && typed
        {
            let len = c.len_utf8();
            let line = after.caret_line().1.to_string();
            let stepped_over = after.text == before.text && after.head == before.head + len && after.text[before.head..].starts_with(*c);
            if stepped_over {
                // A typed closer steps over the one paired with its opener: it shows where it was.
                if let Err(how) = shows(&mut h, before.head, len) {
                    flag(Check::Echo, &line, format!("{c:?} {how}"));
                }
            } else if after.text == before.text {
                flag(Check::Echo, &line, "nothing was written".into());
            } else if after.head < len || !after.text[after.head - len..].starts_with(*c) {
                flag(Check::Echo, &line, format!("the caret isn't after the {c:?} typed"));
            } else if let Err(how) = shows(&mut h, after.head - len, len) {
                flag(Check::Echo, &line, format!("{c:?} {how}"));
            }
        }

        // Locality.
        let purpose = restructures(step, &before);
        let committed = commits(&before, &after, &sets);
        if !matches!(purpose, Restructure::All) {
            let caret_before = before.caret.map(|(r, _)| r);
            let caret_after = after.caret.map(|(r, _)| r);
            for (r, row) in before.rows.iter().enumerate() {
                if Some(r) == caret_before || matches!(purpose, Restructure::Block(b) if b == row.block) || committed.as_ref().is_some_and(|c| c.covers(r, row)) {
                    continue;
                }
                // Follow the line through the key's changes; one they touch was written in.
                let (mut a, mut b) = (row.start, row.end);
                let mut touched = false;
                for set in sets.iter().map(ChangeSet::desc) {
                    if set.changed_ranges(false).iter().any(|&(from, to, _, _)| from <= b && to >= a) {
                        touched = true;
                        break;
                    }
                    (a, b) = (set.map_pos(a, Assoc::After), set.map_pos(b, Assoc::Before));
                }
                if touched {
                    continue;
                }
                let Some(k) = after.rows.iter().position(|x| x.start == a) else {
                    flag(Check::Locality, &row.src, "the line no longer starts a row of its own".into());
                    continue;
                };
                if Some(k) == caret_after {
                    continue;
                }
                let (was, now) = (row.look(), after.rows[k].look());
                if was != now {
                    let mut what = Vec::new();
                    if was.0 != now.0 {
                        what.push(format!("kind {}→{}", was.0, now.0));
                    }
                    if was.1 != now.1 || was.2 != now.2 {
                        what.push(format!("size {:.1}/{:.1}→{:.1}/{:.1}", was.1, was.2, now.1, now.2));
                    }
                    if was.3 != now.3 {
                        what.push(format!("indent {:.1}→{:.1}", was.3, now.3));
                    }
                    if was.4 != now.4 {
                        what.push(format!("gutter {:?}→{:?}", was.4, now.4));
                    }
                    let kinds: Vec<&str> = what.iter().map(|w| w.split(' ').next().unwrap()).collect();
                    let signature_line = format!("{} [{}]", row.src, kinds.join(","));
                    flag(Check::Locality, &signature_line, what.join("; "));
                }
            }
        }

        // Stability: the caret on the same line, the line's top where it was.
        let (line0, line1) = (before.caret_line().0, after.caret_line().0);
        if line0 == line1
            && let (Some(r0), Some(r1)) = (before.caret_row(), after.caret_row())
        {
            let dy = r1.top - r0.top;
            if dy.abs() > 0.5 {
                let own = if r0.kind() != r1.kind() { format!("; its own line went {}→{}", r0.kind(), r1.kind()) } else { String::new() };
                let line = after.caret_line().1.to_string();
                flag(Check::Stability, &line, format!("the caret's line moved {dy:+.1} px{own}"));
            }
        }

        // Undo symmetry.
        if matches!(step, Step::Key(k) if k == "backspace" && !took)
            && let Some(prior) = before_typed.take()
        {
            // Named by the line as it was before the Backspace: what the writer typed.
            let line = before.caret_line().1.to_string();
            if after.text != prior.text {
                flag(Check::Undo, &line, format!("bytes {:?} → {:?}, not back to {:?}", before.text, after.text, prior.text));
            } else {
                let look = |s: &Shot| s.rows.iter().map(|r| (r.kind(), r.shown.clone(), r.inset, r.gutter.clone(), r.text)).collect::<Vec<_>>();
                if look(&after) != look(&prior) {
                    flag(Check::Undo, &line, "the bytes came back but the display didn't".into());
                }
            }
        }
        before_typed = match step {
            Step::Char(_) if typed && after.text != before.text => Some(before),
            _ => None,
        };
        trace.push((key, after.text.clone(), after.render()));
    }
    let end = shot(&mut h);
    Run { setup, violations, text: end.text.clone(), end, trace }
}

fn perform(h: &mut Harness, step: &Step) {
    match step {
        Step::Char(c) => {
            let key = Keystroke { modifiers: Modifiers::default(), key: c.to_lowercase().to_string(), key_char: Some(c.to_string()) };
            h.with_window(|_, window, cx| {
                window.dispatch_keystroke(key, cx);
            });
            h.frame();
        }
        // ⇧Tab types nothing on a Mac when its command doesn't apply (AppKit inserts no back-tab), where the
        // headless window would type a tab: its action goes instead of the keystroke.
        Step::Key(k) if k == "shift-tab" => {
            h.with_window(|_, window, cx| window.dispatch_action(Box::new(crate::keymap::InsertBacktab), cx));
            h.frame();
        }
        Step::Key(k) => h.press(k),
        Step::Paste(t) => h.update(|ed, cx| {
            ed.paste(t, false, cx);
        }),
        Step::Pause => h.frame(),
        Step::Click(needle) => {
            let text = h.text();
            let pos = text.find(needle.as_str()).unwrap_or_else(|| panic!("<click:{needle}>: not in {text:?}")) + needle.len();
            let p = h.point_at(pos);
            h.click(p, 1);
        }
        Step::ClickBox => {
            let head = h.main().head();
            let center = h.read(|ed| {
                let (i, start, _) = ed.state().syntax().block_at(head)?;
                let layout = ed.view.laid.get(&i)?;
                let p = ed.view.placement?;
                let indent = f32::from(ed.style.indent);
                let line_start = ed.text().to_string()[..head].rfind('\n').map_or(0, |n| n + 1);
                let (_, _, r) = layout.checkboxes(indent).find(|(src, _, _)| start + src.start >= line_start && start + src.start <= head)?;
                let top = p.origin_y() + ed.view.heights.top_of(i);
                Some(point(px(p.column_left + (r.left + r.right) / 2.0), px(top + (r.top + r.bottom) / 2.0)))
            });
            let center = center.expect("<click-box>: no checkbox on the caret's line");
            h.click(center, 1);
        }
    }
}

/// pile's Vim keys (`pile_vim`), fed as the pad feeds them and their effects applied as the pad applies them to
/// the editor (`pile::pad::Pad::apply_vim`): edits as typing, carets and selections, Tab and ⇧Tab on list items,
/// undo, the yank register. A session can't use what needs the window (leader keys, saving, links).
#[derive(Default)]
struct VimKeys {
    vim: pile_vim::Vim,
    clipboard: Option<String>,
}

impl VimKeys {
    /// Gives `step` to Vim; whether it took it (else the editor gets it as usual: typing in Insert mode).
    fn press(&mut self, h: &mut Harness, step: &Step) -> bool {
        let key = match step {
            Step::Char(c) => pile_vim::Key::char(*c),
            Step::Key(k) => match k.strip_prefix("ctrl-") {
                Some(c) if c.chars().count() == 1 => pile_vim::Key::ctrl(c.chars().next().unwrap()),
                // ⌘ keys are pile's, never Vim's.
                _ if k.starts_with("cmd-") => return false,
                _ => pile_vim::Key::named(k),
            },
            _ => return false,
        };
        let state = h.read(|ed| ed.state().clone());
        let text = state.doc().to_string();
        let main = state.selection().main();
        let clipboard = self.clipboard.clone();
        let read = move || clipboard.clone();
        let stops = |at: usize| {
            let line = state.doc().line_at(at.min(state.doc().len()));
            (pile_markdown::commands::marker_floor(&state, &line), pile_markdown::commands::caret_floor(&state, &line))
        };
        let cx = pile_vim::Ctx {
            text: &text,
            selection: main.from()..main.to(),
            clipboard: &read,
            page_lines: 30,
            page_start: state.fold().map_or(0, |fold| fold.end),
            page: (!state.config().shows_source()).then_some(&stops as &dyn Fn(usize) -> (usize, usize)),
        };
        let Some(effects) = self.vim.key(&key, &cx) else { return false };
        for effect in effects {
            self.apply(h, effect);
        }
        true
    }

    fn apply(&mut self, h: &mut Harness, effect: pile_vim::Effect) {
        use pile_markdown::{Input, Selection, TransactionSpec, UserEvent};
        use pile_vim::Effect;
        match effect {
            Effect::Edit { range, text } if range.is_empty() && text.is_empty() => {}
            Effect::Edit { range, text } => {
                let at = range.start + text.len();
                let spec = TransactionSpec::edits([pile_markdown::Edit::replace(range, text)])
                    .with_selection(Selection::cursor(at))
                    .with_user_event(UserEvent::Input(Input::Type))
                    .scrolled();
                h.update(|ed, cx| {
                    ed.dispatch(Some(spec), cx);
                });
            }
            Effect::Cursor(at) => h.select(Selection::cursor(at)),
            Effect::Nest { out, count } => {
                h.update(|ed, cx| {
                    let spec = pile_markdown::commands::structure::nest_list_items(ed.state(), out, count);
                    ed.dispatch(spec, cx);
                });
                let at = h.main().from();
                h.select(Selection::cursor(at));
            }
            Effect::Select { range, head } => {
                let backward = head == range.start || head < range.end && head - range.start < range.end - head;
                h.select(if backward { Selection::range(range.end, range.start) } else { Selection::range(range.start, range.end) });
            }
            Effect::Clipboard(text) => self.clipboard = Some(text),
            Effect::Undo | Effect::Redo => {
                h.update(|ed, cx| {
                    if effect == Effect::Undo {
                        ed.undo(cx);
                    } else {
                        ed.redo(cx);
                    }
                });
                let at = h.main().from();
                h.select(Selection::cursor(at));
            }
            Effect::RowDown => h.press("down"),
            Effect::RowUp => h.press("up"),
            other => panic!("{other:?} needs pile's window: a session can't replay it"),
        }
    }
}

// --- Verdicts. ---

/// What fails a session under one setup: violations not allowed, allowances that didn't happen, the wrong bytes.
fn verdict(session: &Session, run: &Run) -> Vec<String> {
    let mut failures = Vec::new();
    let allowed: Vec<&Allow> = session.allow.iter().filter(|a| a.setup == run.setup).collect();
    for v in &run.violations {
        if !allowed.iter().any(|a| a.signature == v.signature) {
            failures.push(format!("step {} {}: {} — {}", v.step, v.key, v.signature, v.detail));
        }
    }
    for a in allowed {
        if !run.violations.iter().any(|v| v.signature == a.signature) {
            failures.push(format!("expected but didn't happen: {} ({})", a.signature, a.label()));
        }
    }
    if let Expect::Bytes(want) = session.expectation(run.setup)
        && *want != run.text
    {
        failures.push(format!("bytes: got {:?}, the writer expects {want:?}", run.text));
    }
    failures
}

fn check(name: &str) {
    let session = load(name);
    let mut failures = Vec::new();
    for &setup in &session.setups {
        let run = run(&session, setup);
        failures.extend(verdict(&session, &run).into_iter().map(|f| format!("[{}] {f}", setup.name())));
    }
    assert!(failures.is_empty(), "{} ({}):\n{}", session.name, session.title, failures.join("\n"));
}

macro_rules! sessions {
    ($($(#[$meta:meta])* $test:ident => $file:literal;)*) => {
        const SESSIONS: &[&str] = &[$($file),*];
        $(
            #[test]
            $(#[$meta])*
            fn $test() {
                check($file);
            }
        )*
    };
}

sessions! {
    journal_entry => "01-journal-entry";
    todo_list => "02-todo-list";
    check_tasks => "03-check-tasks";
    meeting_notes => "04-meeting-notes";
    numbered_past_nine => "05-numbered-past-nine";
    quote => "06-quote";
    table => "07-table";
    pasted_link => "08-pasted-link";
    code_fence => "09-code-fence";
    typo_fix => "10-typo-fix";
    remove_list_marker => "11-remove-list-marker";
    heading_after_writing => "12-heading-after-writing";
    heading_by_shortcut => "13-heading-by-shortcut";
    under_a_heading => "14-under-a-heading";
    list_then_paragraph => "15-list-then-paragraph";
    separator => "16-separator";
    separator_straight_under => "17-separator-straight-under";
    emphasis_typed => "18-emphasis-typed";
    bold_by_shortcut => "19-bold-by-shortcut";
    dash_under_text => "20-dash-under-text";
    lone_dash => "21-lone-dash";
    prose_starting_with_symbols => "22-prose-starting-with-symbols";
    nested_task_shift_tab => "23-nested-task-shift-tab";
    enter_twice_ends_checklist => "24-enter-twice-ends-checklist";
    backspace_empty_bullet => "25-backspace-empty-bullet";
    insert_into_numbered_list => "26-insert-into-numbered-list";
    line_break_in_item => "27-line-break-in-item";
    long_paragraph => "28-long-paragraph";
    inline_code => "29-inline-code";
    link_typed => "30-link-typed";
    undo_after_pause => "31-undo-after-pause";
    year_at_line_start => "32-year-at-line-start";
    backspace_heading_to_text => "33-backspace-heading-to-text";
    star_bullets => "34-star-bullets";
    task_list_under_heading => "35-task-list-under-heading";
    code_fence_mid_page => "36-code-fence-mid-page";
    nested_bullets => "37-nested-bullets";
    tab_after_typing_task => "38-tab-after-typing-task";
    table_enter_for_next_row => "39-table-enter-for-next-row";
    enter_on_empty_nested_task => "40-enter-on-empty-nested-task";
    done_task_then_enter => "41-done-task-then-enter";
    backspace_empty_task => "42-backspace-empty-task";
    lone_markers_change_of_mind => "43-lone-markers-change-of-mind";
    shift_tab_empty_nested_task => "44-shift-tab-empty-nested-task";
    tick_a_box_by_typing => "45-tick-a-box-by-typing";
    heading_level_by_backspace => "46-heading-level-by-backspace";
    renumber_by_typing => "47-renumber-by-typing";
    cmd_left_on_an_item => "48-cmd-left-on-an-item";
    vim_tab_in_normal_mode => "49-vim-tab-in-normal-mode";
    vim_counted_shift_tab_over_a_selection => "50-vim-counted-shift-tab";
    vim_line_motions_on_the_page => "51-vim-line-motions-on-the-page";
}

#[test]
fn every_session_file_has_a_test() {
    let files = session_names();
    let missing: Vec<&String> = files.iter().filter(|f| !SESSIONS.contains(&f.as_str())).collect();
    let stale: Vec<&&str> = SESSIONS.iter().filter(|s| !files.iter().any(|f| f == *s)).collect();
    assert!(missing.is_empty() && stale.is_empty(), "files without a test: {missing:?}; tests without a file: {stale:?}");
    for name in &files {
        load(name);
    }
}

// --- The report. ---

fn report_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
        .join("sessions")
}

fn fence(s: &str) -> String {
    format!("```\n{}```\n", if s.ends_with('\n') || s.is_empty() { s.to_string() } else { format!("{s}\n") })
}

#[test]
#[ignore = "run by hand: writes target/sessions/report.md"]
fn writing_sessions_report() {
    let only = std::env::var("SESSION").ok();
    let mut out = String::from("# Writing sessions: every violation\n\n");
    let mut summary = String::from("| session | setup | echo | locality | stability | undo | bytes |\n|---|---|---|---|---|---|---|\n");
    let mut json = Vec::new();
    for name in session_names().into_iter().filter(|n| only.as_ref().is_none_or(|o| n.contains(o.as_str()))) {
        let session = load(&name);
        for &setup in &session.setups {
            let run = run(&session, setup);
            let count = |c: Check| run.violations.iter().filter(|v| v.check == c).count();
            let expect = session.expectation(setup).clone();
            let bytes = match &expect {
                Expect::Bytes(want) if *want == run.text => "ok".to_string(),
                Expect::Bytes(_) => "**differ**".to_string(),
                Expect::Unsure(_) => "unsure".to_string(),
            };
            let _ = writeln!(summary, "| {name} | {} | {} | {} | {} | {} | {bytes} |", setup.name(), count(Check::Echo), count(Check::Locality), count(Check::Stability), count(Check::Undo));
            let _ = writeln!(out, "## {name} [{}]: {}\n", setup.name(), session.title);
            let keys: String = session.steps(setup).iter().map(Step::label).collect();
            let _ = writeln!(out, "Keys: `{keys}`\n");
            match &expect {
                Expect::Bytes(want) => {
                    let _ = writeln!(out, "Bytes: {} — got `{:?}`, expected `{:?}`\n", if *want == run.text { "as expected" } else { "**differ**" }, run.text, want);
                }
                Expect::Unsure(why) => {
                    let _ = writeln!(out, "Bytes (expectation unsure: {why}): `{:?}`\n", run.text);
                }
            }
            let _ = writeln!(out, "The page at the end:\n{}", fence(&run.end.render()));
            for v in &run.violations {
                let allowed = session.allow.iter().find(|a| a.setup == setup && a.signature == v.signature);
                let _ = writeln!(
                    out,
                    "### step {} `{}` — {}{}\n\n`{}`\n\n{}\n\nbefore `{:?}`:\n{}\nafter `{:?}`:\n{}",
                    v.step,
                    v.key,
                    v.check.name(),
                    allowed.map_or(String::new(), |a| format!(" ({})", a.label())),
                    v.signature,
                    v.detail,
                    v.before.text,
                    fence(&v.before.render()),
                    v.after.text,
                    fence(&v.after.render()),
                );
            }
            // The bytes and the page after each key that isn't plain typing.
            let _ = writeln!(out, "<details><summary>trace</summary>\n");
            for (k, (key, text, page)) in run.trace.iter().enumerate() {
                let typing = key.chars().count() == 1 || key == "<sp>";
                if !typing || run.violations.iter().any(|v| v.step == k) {
                    let _ = writeln!(out, "{k:>3} {key} {text:?}\n{}", fence(page));
                }
            }
            let _ = writeln!(out, "\n</details>\n");
            let violations: Vec<serde_json::Value> = run
                .violations
                .iter()
                .map(|v| {
                    let allowed = session.allow.iter().find(|a| a.setup == setup && a.signature == v.signature).map(Allow::label);
                    serde_json::json!({
                        "step": v.step, "key": v.key, "check": v.check.name(), "signature": v.signature, "detail": v.detail,
                        "allowed": allowed, "before": v.before.text, "after": v.after.text,
                        "before_page": v.before.render(), "after_page": v.after.render(),
                    })
                })
                .collect();
            let (expected, unsure) = match &expect {
                Expect::Bytes(want) => (Some(want.clone()), None),
                Expect::Unsure(why) => (None, Some(why.clone())),
            };
            json.push(serde_json::json!({
                "session": name, "title": session.title, "setup": setup.name(), "keys": keys,
                "got": run.text, "expected": expected, "unsure": unsure, "page": run.end.render(), "violations": violations,
            }));
        }
    }
    let dir = report_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("report.md"), format!("{summary}\n{out}")).unwrap();
    std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&json).unwrap()).unwrap();
    println!("{}", dir.join("report.md").display());
}

