//! Vim keys for the page, as a state machine with no GPUI in it: a key and the page's text go in,
//! effects come out (edits, caret moves, selections, the clipboard), and the pad applies them
//! through the editor, so every vim edit is an ordinary, undoable, logged change.
//!
//! What's here is the part of Vim people use for prose: Normal, Insert, Visual and Visual Line
//! modes; counts; motions (`h j k l w b e W B E 0 ^ $ gg G { } f F t T ; , % + - gj gk`, Ctrl-D/U);
//! the operators `d c y > <` with any motion or text object (`iw aw iW aW` quotes, brackets, `ip
//! ap`); `x X s S r D C Y p P J ~ u` Ctrl-R; `i a I A o O`; `.`; Tab and Shift-Tab on list items
//! (as the page's own Tab and Shift-Tab); search with `/ ? n N * #`; a
//! small command line (`:w`, `:q`, `:wq`, `:x`, `:N`); `gd` / `gD` to follow the link under the
//! caret here or in a new window; and Space as the leader (`Leader`). Yanks and deletes go to the
//! system clipboard (as `clipboard=unnamed`), and `p` pastes whatever is on it.
//!
//! Positions are byte offsets into the text, always on character boundaries. In Normal mode the
//! caret sits on a character (never past the last one of a non-empty line). On the page a line's
//! block marker hides until the caret steps into it (`Ctx::page`): `0` goes to the marker's start,
//! `^` and `I` to where the line's text starts, `h` stops at the marker's start.

use std::ops::Range;

/// One keystroke, as Vim sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The key's name: `escape`, `enter`, `backspace`, `left`, …, or the character for printable
    /// keys.
    pub name: String,
    /// The character it types, if any.
    pub ch: Option<char>,
    pub ctrl: bool,
}

impl Key {
    pub fn char(c: char) -> Self {
        Key {
            name: c.to_string(),
            ch: Some(c),
            ctrl: false,
        }
    }

    pub fn named(name: &str) -> Self {
        Key {
            name: name.to_owned(),
            ch: None,
            ctrl: false,
        }
    }

    pub fn ctrl(c: char) -> Self {
        Key {
            name: c.to_string(),
            ch: None,
            ctrl: true,
        }
    }

    fn is_escape(&self) -> bool {
        self.name == "escape" || (self.ctrl && self.name == "[")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// What the page should do, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Replace `range` with `text` as one undoable edit; the caret ends after the new text.
    Edit {
        range: Range<usize>,
        text: String,
    },
    /// Put the caret at this offset.
    Cursor(usize),
    /// Nest the list items the selection touches under the item before (`out`: move them out one
    /// level), as the page's Tab and Shift-Tab do, `count` times over the selection each time
    /// leaves (one undo step); then put the caret at the selection's start.
    Nest { out: bool, count: usize },
    /// Select `range`; `head` is where its moving end is (Visual mode's caret), to keep in view.
    Select { range: Range<usize>, head: usize },
    /// Put this on the system clipboard.
    Clipboard(String),
    Undo,
    Redo,
    /// Move the caret by one displayed (wrapped) row.
    RowDown,
    RowUp,
    /// `:w`, `:q`.
    Save,
    Close,
    /// A leader key (Space, then a key): something for the window to open.
    Leader(Leader),
    /// `gd`: go to the link under the caret.
    FollowLink,
    /// `gD`: open the link under the caret in a new window.
    FollowLinkInNewWindow,
}

/// What `Space` and the next key open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leader {
    /// `Space Space`: find a file.
    FindFile,
    /// `Space /`: search the text of every file.
    SearchText,
    /// `Space e`: the sidebar's files (again to close).
    Files,
    /// `Space o`: the sidebar's outline (again to close).
    Outline,
    /// `Space a`: the Ask panel.
    Ask,
    /// `Space t`: today's page.
    Today,
    /// `Space h`: the page's history.
    History,
    /// `Space n`: a new note.
    NewNote,
}

/// The key after `Space` for each leader; the shortcuts list reads it too.
pub const LEADER_KEYS: [(char, Leader); 8] = [
    (' ', Leader::FindFile),
    ('/', Leader::SearchText),
    ('e', Leader::Files),
    ('o', Leader::Outline),
    ('a', Leader::Ask),
    ('t', Leader::Today),
    ('h', Leader::History),
    ('n', Leader::NewNote),
];

/// What the page is showing, as Vim needs it.
pub struct Ctx<'a> {
    pub text: &'a str,
    /// The editor's selection (empty: the caret).
    pub selection: Range<usize>,
    /// The system clipboard, read only when pasting.
    pub clipboard: &'a dyn Fn() -> Option<String>,
    /// How many lines fit on screen (Ctrl-D and Ctrl-U move half of it).
    pub page_lines: usize,
    /// Where the page starts: after the frontmatter the editor folds away (`/` never finds a
    /// match inside it, PLAN-editor D26); 0 when nothing is folded.
    pub page_start: usize,
    /// On the page, the line holding an offset: its first caret stop (the start of its block
    /// marker, which shows as source while the caret is in it) and where its text starts. `None`
    /// in source, and for text Vim edits on its own (a `.` being replayed), where every byte is
    /// a stop.
    pub page: Option<&'a dyn Fn(usize) -> (usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Exclusive,
    Inclusive,
    Linewise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    Down,
    Up,
    LineStart,
    FirstNonBlank,
    LineEnd,
    WordStart(bool),
    WordEnd(bool),
    WordBack(bool),
    FileStart,
    FileEnd,
    ParagraphNext,
    ParagraphPrev,
    Find { c: char, forward: bool, till: bool },
    RepeatFind { reverse: bool },
    Match,
    HalfDown,
    HalfUp,
    NextLine,
    PrevLine,
    SearchNext { reverse: bool },
    RowDown,
    RowUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wait {
    #[default]
    None,
    /// After `g`.
    G,
    /// After `Space`, the leader.
    Leader,
    /// After `f F t T`.
    Find { forward: bool, till: bool },
    /// After `r`.
    Replace,
    /// After `i` or `a` with an operator pending, or in Visual mode.
    Object { inner: bool },
}

#[derive(Clone, Debug)]
struct Change {
    keys: Vec<Key>,
    /// What was typed in the Insert mode the change ended in.
    inserted: Option<String>,
}

/// Where an Insert mode began, to record what was typed for `.`.
#[derive(Clone, Debug)]
struct InsertStart {
    at: usize,
    len: usize,
    keys: Vec<Key>,
}

pub struct Vim {
    mode: Mode,
    /// Visual mode's ends: where it started and where the caret is.
    anchor: usize,
    head: usize,
    count: Option<usize>,
    op: Option<Op>,
    op_count: Option<usize>,
    wait: Wait,
    /// The column `j` and `k` aim for (in characters); `usize::MAX` after `$`.
    goal: Option<usize>,
    find: Option<(char, bool, bool)>,
    search: Option<(String, bool)>,
    /// `/`, `?` or `:` and what's been typed after it.
    cmdline: Option<(char, String)>,
    /// The last yank or delete, to know whether the clipboard holds whole lines.
    register: Option<(String, bool)>,
    /// The keys of the command being typed.
    keys: Vec<Key>,
    last_change: Option<Change>,
    insert: Option<InsertStart>,
    replaying: bool,
}

impl Default for Vim {
    fn default() -> Self {
        Self::new()
    }
}

impl Vim {
    pub fn new() -> Self {
        Vim {
            mode: Mode::Normal,
            anchor: 0,
            head: 0,
            count: None,
            op: None,
            op_count: None,
            wait: Wait::None,
            goal: None,
            find: None,
            search: None,
            cmdline: None,
            register: None,
            keys: Vec::new(),
            last_change: None,
            insert: None,
            replaying: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Back to Normal mode with nothing pending (a new document).
    pub fn reset_mode(&mut self) {
        self.mode = Mode::Normal;
        self.insert = None;
        self.cmdline = None;
        self.reset();
    }

    /// What to show while keys are pending: the command line, a partial command, or the mode.
    pub fn status(&self) -> Option<String> {
        if let Some((c, text)) = &self.cmdline {
            return Some(format!("{c}{text}"));
        }
        if !self.keys.is_empty() {
            let typed: String = self
                .keys
                .iter()
                .map(|k| match k.ch {
                    Some(' ') => "␣".to_owned(),
                    Some(c) => c.to_string(),
                    None => format!("<{}>", k.name),
                })
                .collect();
            return Some(typed);
        }
        match self.mode {
            Mode::Visual => Some("VISUAL".to_owned()),
            Mode::VisualLine => Some("VISUAL LINE".to_owned()),
            Mode::Normal | Mode::Insert => None,
        }
    }

    /// Handles a key. `None` means Vim doesn't take it and it should do what it normally does
    /// (typing in Insert mode, ⌘ shortcuts anywhere).
    pub fn key(&mut self, key: &Key, cx: &Ctx) -> Option<Vec<Effect>> {
        match self.mode {
            Mode::Insert if key.is_escape() => Some(self.escape_insert(cx)),
            Mode::Insert => None,
            _ => Some(self.command(key, cx)),
        }
    }

    /// Leaves Insert mode: the caret steps back onto the last character typed, and what was
    /// typed is kept for `.`.
    pub fn escape_insert(&mut self, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let caret = cx.selection.start.min(t.len());
        if let Some(start) = self.insert.take()
            && !self.replaying
        {
            let typed = t.len() >= start.len
                && caret >= start.at
                && caret - start.at == t.len() - start.len
                && t.is_char_boundary(start.at);
            self.last_change = Some(Change {
                keys: start.keys,
                inserted: typed.then(|| t[start.at..caret].to_owned()),
            });
        }
        self.mode = Mode::Normal;
        self.goal = None;
        let back = if caret > line_start(t, caret) {
            prev(t, caret)
        } else {
            caret
        };
        vec![Effect::Cursor(clamp_normal(t, back))]
    }

    fn reset(&mut self) {
        self.count = None;
        self.op = None;
        self.op_count = None;
        self.wait = Wait::None;
        self.keys.clear();
    }

    /// Ends a command; a change is kept for `.`.
    fn finish(&mut self, change: bool) {
        if change && !self.replaying {
            self.last_change = Some(Change {
                keys: std::mem::take(&mut self.keys),
                inserted: None,
            });
        }
        self.reset();
    }

    fn cursor(&self, cx: &Ctx) -> usize {
        match self.mode {
            Mode::Visual | Mode::VisualLine => self.head.min(cx.text.len()),
            _ => clamp_normal(cx.text, cx.selection.start.min(cx.text.len())),
        }
    }

    fn visual(&self) -> bool {
        matches!(self.mode, Mode::Visual | Mode::VisualLine)
    }

    /// (repeat count, whether one was typed): counts before and after an operator multiply.
    fn take_count(&mut self) -> (usize, bool) {
        let typed = self.count.is_some() || self.op_count.is_some();
        let n = self.op_count.unwrap_or(1) * self.count.unwrap_or(1);
        self.count = None;
        self.op_count = None;
        (n.clamp(1, 10_000), typed)
    }

    fn command(&mut self, key: &Key, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        if self.cmdline.is_some() {
            return self.cmdline_key(key, cx);
        }
        // A selection made with the mouse is Visual mode.
        if self.mode == Mode::Normal && !cx.selection.is_empty() && self.keys.is_empty() {
            self.mode = Mode::Visual;
            self.anchor = cx.selection.start;
            self.head = prev(t, cx.selection.end);
        }
        if self.visual() && (self.head > t.len() || self.anchor > t.len()) {
            self.mode = Mode::Normal;
        }
        self.keys.push(key.clone());

        match std::mem::take(&mut self.wait) {
            Wait::None => {}
            Wait::G => {
                return match key.ch {
                    Some('g') => self.motion(Motion::FileStart, cx),
                    Some('j') => self.motion(Motion::RowDown, cx),
                    Some('k') => self.motion(Motion::RowUp, cx),
                    Some('d') if self.op.is_none() && !self.visual() => {
                        self.finish_with(Effect::FollowLink)
                    }
                    Some('D') if self.op.is_none() && !self.visual() => {
                        self.finish_with(Effect::FollowLinkInNewWindow)
                    }
                    _ => self.cancel(),
                };
            }
            Wait::Leader => {
                let Some(&(_, leader)) = LEADER_KEYS.iter().find(|(k, _)| Some(*k) == key.ch)
                else {
                    return self.cancel();
                };
                return self.finish_with(Effect::Leader(leader));
            }
            Wait::Find { forward, till } => {
                return match key.ch {
                    Some(c) => {
                        self.find = Some((c, forward, till));
                        self.motion(Motion::Find { c, forward, till }, cx)
                    }
                    None => self.cancel(),
                };
            }
            Wait::Replace => {
                return match key.ch {
                    Some(c) => self.replace_chars(c, cx),
                    None => self.cancel(),
                };
            }
            Wait::Object { inner } => {
                return match key.ch {
                    Some(c) => self.object(c, inner, cx),
                    None => self.cancel(),
                };
            }
        }

        if key.is_escape() {
            return self.escape(cx);
        }
        if key.ctrl {
            return match key.name.as_str() {
                "r" if self.op.is_none() && !self.visual() => {
                    let (n, _) = self.take_count();
                    self.finish(false);
                    vec![Effect::Redo; n]
                }
                "d" => self.motion(Motion::HalfDown, cx),
                "u" => self.motion(Motion::HalfUp, cx),
                _ => self.cancel(),
            };
        }
        match key.name.as_str() {
            "left" | "backspace" => return self.motion(Motion::Left, cx),
            "right" => return self.motion(Motion::Right, cx),
            "up" => return self.motion(Motion::Up, cx),
            "down" => return self.motion(Motion::Down, cx),
            // Home lands where the line's text starts, as it does outside Vim (`0` is the first column).
            "home" => return self.motion(Motion::FirstNonBlank, cx),
            "end" => return self.motion(Motion::LineEnd, cx),
            "enter" => return self.motion(Motion::NextLine, cx),
            "tab" | "shift-tab" if self.op.is_none() => return self.nest(key.name == "shift-tab"),
            _ => {}
        }
        let Some(c) = key.ch else {
            return self.cancel();
        };

        if c.is_ascii_digit() && (c != '0' || self.count.is_some()) {
            let digit = c as usize - '0' as usize;
            self.count = Some((self.count.unwrap_or(0) * 10 + digit).min(10_000));
            return Vec::new();
        }
        if (self.op.is_some() || self.visual()) && (c == 'i' || c == 'a') {
            self.wait = Wait::Object { inner: c == 'i' };
            return Vec::new();
        }
        // Space is the leader in Normal and Visual mode (`Space Space`, `Space /`, `Space a` on
        // a selection), as in LazyVim.
        if c == ' ' && self.op.is_none() && self.count.is_none() {
            self.wait = Wait::Leader;
            return Vec::new();
        }

        let motion = match c {
            'h' => Some(Motion::Left),
            'l' | ' ' => Some(Motion::Right),
            'j' => Some(Motion::Down),
            'k' => Some(Motion::Up),
            '0' => Some(Motion::LineStart),
            '^' => Some(Motion::FirstNonBlank),
            '$' => Some(Motion::LineEnd),
            'w' => Some(Motion::WordStart(false)),
            'W' => Some(Motion::WordStart(true)),
            'e' => Some(Motion::WordEnd(false)),
            'E' => Some(Motion::WordEnd(true)),
            'b' => Some(Motion::WordBack(false)),
            'B' => Some(Motion::WordBack(true)),
            'G' => Some(Motion::FileEnd),
            '}' => Some(Motion::ParagraphNext),
            '{' => Some(Motion::ParagraphPrev),
            ';' => Some(Motion::RepeatFind { reverse: false }),
            ',' => Some(Motion::RepeatFind { reverse: true }),
            '%' => Some(Motion::Match),
            '+' => Some(Motion::NextLine),
            '-' => Some(Motion::PrevLine),
            'n' => Some(Motion::SearchNext { reverse: false }),
            'N' => Some(Motion::SearchNext { reverse: true }),
            _ => None,
        };
        if let Some(motion) = motion {
            return self.motion(motion, cx);
        }
        match c {
            'g' => {
                self.wait = Wait::G;
                return Vec::new();
            }
            'f' | 'F' | 't' | 'T' => {
                self.wait = Wait::Find {
                    forward: c == 'f' || c == 't',
                    till: c == 't' || c == 'T',
                };
                return Vec::new();
            }
            _ => {}
        }

        if self.visual() {
            return self.visual_command(c, cx);
        }

        if let Some(op) = operator(c) {
            if self.op == Some(op) {
                // `dd`, `cc`, `yy`, `>>`, `<<`: whole lines.
                return self.lines(op, cx);
            }
            if self.op.is_some() {
                return self.cancel();
            }
            self.op = Some(op);
            self.op_count = self.count.take();
            return Vec::new();
        }
        if self.op.is_some() {
            return self.cancel();
        }
        self.normal_command(c, cx)
    }

    fn cancel(&mut self) -> Vec<Effect> {
        self.reset();
        Vec::new()
    }

    /// Ends a command that isn't a change, with one effect.
    fn finish_with(&mut self, effect: Effect) -> Vec<Effect> {
        self.finish(false);
        vec![effect]
    }

    /// Tab and Shift-Tab (`out`) in Normal and Visual mode: the page's own, nesting the list items
    /// the caret's line or the selection touches under the item before, or moving them out one
    /// level; a count repeats it, and Visual mode ends. The editor makes the change, so `.`
    /// doesn't repeat it.
    fn nest(&mut self, out: bool) -> Vec<Effect> {
        let (n, _) = self.take_count();
        if self.visual() {
            self.mode = Mode::Normal;
        }
        self.finish(false);
        vec![Effect::Nest { out, count: n }]
    }

    fn escape(&mut self, cx: &Ctx) -> Vec<Effect> {
        self.reset();
        if self.visual() {
            self.mode = Mode::Normal;
            return vec![Effect::Cursor(clamp_normal(cx.text, self.head))];
        }
        Vec::new()
    }

    // ---- motions ------------------------------------------------------------------------

    fn motion(&mut self, motion: Motion, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let from = self.cursor(cx);
        let (n, typed) = self.take_count();
        let op = self.op.take();
        // Display rows exist only on screen: as a plain motion they're the editor's; with an
        // operator they act like `j` and `k`.
        if op.is_none() && !self.visual() && matches!(motion, Motion::RowDown | Motion::RowUp) {
            self.finish(false);
            let effect = if motion == Motion::RowDown {
                Effect::RowDown
            } else {
                Effect::RowUp
            };
            return vec![effect; n];
        }
        // `k` on the page's first line opens the frontmatter folded above it (PLAN-editor D26),
        // as ↑ does: the editor's own vertical motion, which knows the fold.
        if op.is_none()
            && !self.visual()
            && motion == Motion::Up
            && cx.page_start > 0
            && line_of(t, from) <= line_of(t, cx.page_start.min(t.len()))
        {
            self.finish(false);
            return vec![Effect::RowUp];
        }
        // `cw` on a word is `ce`.
        let motion = match (op, motion) {
            (Some(Op::Change), Motion::WordStart(big))
                if ch(t, from).is_some_and(|c| !c.is_whitespace()) =>
            {
                Motion::WordEnd(big)
            }
            _ => motion,
        };
        let Some((to, kind)) = self.target(motion, n, typed, from, op.is_some(), cx) else {
            return self.cancel();
        };
        if !matches!(
            motion,
            Motion::Down
                | Motion::Up
                | Motion::HalfDown
                | Motion::HalfUp
                | Motion::RowDown
                | Motion::RowUp
                | Motion::LineEnd
        ) {
            self.goal = None;
        }
        match op {
            Some(op) => self.apply(op, from, to, kind, cx),
            None if self.visual() => {
                self.head = to.min(t.len());
                self.finish(false);
                vec![self.selection(t)]
            }
            None => {
                self.finish(false);
                let mut at = clamp_normal(t, to);
                // A line motion lands in the text, never in a marker it would show (an empty
                // item's text starts at its end: the caret stands there).
                if cx.page.is_some() && kind == Kind::Linewise {
                    at = at.max(text_start(cx, to));
                }
                vec![Effect::Cursor(at)]
            }
        }
    }

    /// Where `motion` goes from `from`, and how an operator treats the span.
    fn target(
        &mut self,
        motion: Motion,
        n: usize,
        typed: bool,
        from: usize,
        op: bool,
        cx: &Ctx,
    ) -> Option<(usize, Kind)> {
        let t = cx.text;
        let line = line_of(t, from);
        let last = line_of(t, t.len());
        Some(match motion {
            Motion::Left => {
                let start = first_stop(cx, from).min(from);
                let mut i = from;
                for _ in 0..n {
                    if i > start {
                        i = prev(t, i);
                    }
                }
                (i, Kind::Exclusive)
            }
            Motion::Right => {
                let end = line_end(t, from);
                let mut i = from;
                for _ in 0..n {
                    if (op && i < end) || (!op && next(t, i) < end) {
                        i = next(t, i);
                    }
                }
                (i, Kind::Exclusive)
            }
            Motion::Down
            | Motion::Up
            | Motion::HalfDown
            | Motion::HalfUp
            | Motion::RowDown
            | Motion::RowUp => {
                let step = match motion {
                    Motion::HalfDown | Motion::HalfUp => (cx.page_lines / 2).max(1),
                    _ => n,
                };
                let down = matches!(motion, Motion::Down | Motion::HalfDown | Motion::RowDown);
                let target = if down {
                    (line + step).min(last)
                } else {
                    line.saturating_sub(step)
                };
                if target == line {
                    return None;
                }
                // On the page, columns count from where each line's text starts: a line's hidden
                // indentation and its marker are no columns, so `j` never lands in them.
                let goal = *self.goal.get_or_insert_with(|| page_column(cx, from));
                (to_page_column(cx, line_start_at(t, target), goal), Kind::Linewise)
            }
            Motion::LineStart => (first_stop(cx, from), Kind::Exclusive),
            Motion::FirstNonBlank => (text_start(cx, from), Kind::Exclusive),
            Motion::LineEnd => {
                self.goal = Some(usize::MAX);
                let target = line_start_at(t, (line + n - 1).min(last));
                let end = line_end(t, target);
                if end == line_start(t, target) {
                    (end, Kind::Exclusive)
                } else {
                    (prev(t, end), Kind::Inclusive)
                }
            }
            Motion::WordStart(big) => {
                let mut i = from;
                for _ in 0..n {
                    i = word_start(t, i, big);
                }
                // An operator stops at the end of the line the last word was on.
                if op && line_of(t, i) > line && i > line_end(t, from) {
                    let end = line_end(t, prev(t, i));
                    i = if line_start(t, end) == line_start(t, from) || end > from {
                        end
                    } else {
                        i
                    };
                }
                (i, Kind::Exclusive)
            }
            Motion::WordEnd(big) => {
                let mut i = from;
                for _ in 0..n {
                    i = word_end(t, i, big);
                }
                (i, Kind::Inclusive)
            }
            Motion::WordBack(big) => {
                let mut i = from;
                for _ in 0..n {
                    i = word_back(t, i, big);
                }
                (i, Kind::Exclusive)
            }
            Motion::FileStart | Motion::FileEnd => {
                let target = if typed {
                    (n - 1).min(last)
                } else if motion == Motion::FileStart {
                    // The page's first line: the frontmatter folded above it isn't the page's.
                    line_of(t, cx.page_start.min(t.len()))
                } else {
                    last
                };
                (text_start(cx, line_start_at(t, target)), Kind::Linewise)
            }
            Motion::ParagraphNext => {
                let mut l = line;
                for _ in 0..n {
                    while l < last && is_blank_line(t, l) {
                        l += 1;
                    }
                    while l < last && !is_blank_line(t, l) {
                        l += 1;
                    }
                }
                let i = if is_blank_line(t, l) && l != line {
                    line_start_at(t, l)
                } else {
                    t.len()
                };
                (i, Kind::Exclusive)
            }
            Motion::ParagraphPrev => {
                let mut l = line;
                for _ in 0..n {
                    while l > 0 && is_blank_line(t, l) {
                        l -= 1;
                    }
                    while l > 0 && !is_blank_line(t, l) {
                        l -= 1;
                    }
                }
                (line_start_at(t, l), Kind::Exclusive)
            }
            Motion::Find { c, forward, till } => (find_in_line(t, from, c, forward, till, n)?, {
                if forward {
                    Kind::Inclusive
                } else {
                    Kind::Exclusive
                }
            }),
            Motion::RepeatFind { reverse } => {
                let (c, forward, till) = self.find?;
                let forward = forward != reverse;
                let mut at = find_in_line(t, from, c, forward, till, n)?;
                // `;` after `t` steps past the character it stopped before.
                if till && at == from {
                    let step = if forward {
                        next(t, from)
                    } else {
                        prev(t, from)
                    };
                    at = find_in_line(t, step, c, forward, till, n)?;
                }
                let kind = if forward {
                    Kind::Inclusive
                } else {
                    Kind::Exclusive
                };
                (at, kind)
            }
            Motion::Match => (matching_bracket(t, from)?, Kind::Inclusive),
            Motion::NextLine | Motion::PrevLine => {
                let target = if motion == Motion::NextLine {
                    (line + n).min(last)
                } else {
                    line.saturating_sub(n)
                };
                if target == line {
                    return None;
                }
                (text_start(cx, line_start_at(t, target)), Kind::Linewise)
            }
            Motion::SearchNext { reverse } => {
                let (pattern, forward) = self.search.clone()?;
                let mut i = from;
                for _ in 0..n {
                    i = search(t, &pattern, i, forward != reverse, cx.page_start)?;
                }
                (i, Kind::Exclusive)
            }
        })
    }

    // ---- operators ----------------------------------------------------------------------

    /// `dd`, `3yy`, `>>`: the operator over whole lines from the caret's.
    fn lines(&mut self, op: Op, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let from = self.cursor(cx);
        let (n, _) = self.take_count();
        let last = line_of(t, t.len());
        let to_line = (line_of(t, from) + n - 1).min(last);
        let to = line_start_at(t, to_line);
        self.op = None;
        self.apply(op, from, to, Kind::Linewise, cx)
    }

    fn apply(&mut self, op: Op, from: usize, to: usize, kind: Kind, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let (s, e) = if to < from { (to, from) } else { (from, to) };
        let mut kind = kind;
        let mut range = match kind {
            Kind::Exclusive => s..e,
            Kind::Inclusive => s..next(t, e),
            Kind::Linewise => s..e,
        };
        // An exclusive span that ends at the start of a later line ends at the end of the line
        // before it instead; from the start of a line it's whole lines (`:help exclusive`).
        if kind == Kind::Exclusive && range.end > range.start {
            let end = range.end;
            if end < t.len() && end == line_start(t, end) && line_of(t, end) > line_of(t, s) {
                range.end = prev(t, end);
                if s <= first_non_blank(t, line_start(t, s)) {
                    kind = Kind::Linewise;
                    range = s..prev(t, range.end.max(next(t, s)));
                }
            }
        }
        if kind == Kind::Linewise {
            return self.apply_lines(op, line_of(t, range.start), line_of(t, range.end), from, cx);
        }
        let text = t[range.clone()].to_owned();
        match op {
            Op::Yank => {
                self.register = Some((text.clone(), false));
                self.finish(false);
                vec![
                    Effect::Clipboard(text),
                    Effect::Cursor(clamp_normal(t, range.start)),
                ]
            }
            Op::Delete => {
                self.register = Some((text.clone(), false));
                self.finish(true);
                let after = splice(t, range.clone(), "");
                vec![
                    Effect::Clipboard(text),
                    Effect::Edit {
                        range: range.clone(),
                        text: String::new(),
                    },
                    Effect::Cursor(clamp_normal(&after, range.start)),
                ]
            }
            Op::Change => {
                self.register = Some((text.clone(), false));
                let mut effects = vec![
                    Effect::Clipboard(text),
                    Effect::Edit {
                        range: range.clone(),
                        text: String::new(),
                    },
                ];
                effects.extend(self.enter_insert(range.start, t.len() - range.len()));
                effects
            }
            Op::Indent | Op::Outdent => {
                self.apply_lines(op, line_of(t, range.start), line_of(t, range.end), from, cx)
            }
        }
    }

    fn apply_lines(
        &mut self,
        op: Op,
        first: usize,
        last: usize,
        from: usize,
        cx: &Ctx,
    ) -> Vec<Effect> {
        let t = cx.text;
        let start = line_start_at(t, first);
        let end = line_end(t, line_start_at(t, last));
        let mut lines = t[start..end].to_owned();
        lines.push('\n');
        match op {
            Op::Yank => {
                self.register = Some((lines.clone(), true));
                self.finish(false);
                let at = if from < start { start } else { from };
                vec![
                    Effect::Clipboard(lines),
                    Effect::Cursor(clamp_normal(t, at)),
                ]
            }
            Op::Delete => {
                self.register = Some((lines.clone(), true));
                self.finish(true);
                // Take the line break after the lines, or the one before them at the end.
                let range = if end < t.len() {
                    start..end + 1
                } else if start > 0 {
                    start - 1..end
                } else {
                    start..end
                };
                let after = splice(t, range.clone(), "");
                let at = first_non_blank(&after, line_start(&after, range.start.min(after.len())));
                vec![
                    Effect::Clipboard(lines),
                    Effect::Edit {
                        range,
                        text: String::new(),
                    },
                    Effect::Cursor(clamp_normal(&after, at)),
                ]
            }
            Op::Change => {
                self.register = Some((lines.clone(), true));
                let indent = &t[start..first_non_blank(t, start)];
                let effects = vec![
                    Effect::Clipboard(lines),
                    Effect::Edit {
                        range: start..end,
                        text: indent.to_owned(),
                    },
                ];
                let len = t.len() - (end - start) + indent.len();
                let mut effects = effects;
                effects.extend(self.enter_insert(start + indent.len(), len));
                effects
            }
            Op::Indent | Op::Outdent => {
                let shifted: Vec<String> = t[start..end]
                    .split('\n')
                    .map(|line| {
                        if op == Op::Indent {
                            if line.is_empty() {
                                String::new()
                            } else {
                                format!("  {line}")
                            }
                        } else if let Some(rest) = line.strip_prefix('\t') {
                            rest.to_owned()
                        } else {
                            let spaces = line.len() - line.trim_start_matches(' ').len();
                            line[spaces.min(2)..].to_owned()
                        }
                    })
                    .collect();
                let text = shifted.join("\n");
                self.finish(true);
                let after = splice(t, start..end, &text);
                vec![
                    Effect::Edit {
                        range: start..end,
                        text,
                    },
                    Effect::Cursor(clamp_normal(&after, first_non_blank(&after, start))),
                ]
            }
        }
    }

    /// Insert mode at `at`, in a text `len` bytes long once the effects before this apply.
    fn enter_insert(&mut self, at: usize, len: usize) -> Vec<Effect> {
        self.mode = Mode::Insert;
        self.goal = None;
        self.insert = Some(InsertStart {
            at,
            len,
            keys: std::mem::take(&mut self.keys),
        });
        self.reset();
        vec![Effect::Cursor(at)]
    }

    fn object(&mut self, c: char, inner: bool, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let from = self.cursor(cx);
        let (n, _) = self.take_count();
        if c == 'p' {
            let (first, last) = paragraph_lines(t, from, inner);
            if self.visual() {
                self.mode = Mode::VisualLine;
                self.anchor = line_start_at(t, first);
                self.head = line_start_at(t, last);
                self.finish(false);
                return vec![self.selection(t)];
            }
            let Some(op) = self.op.take() else {
                return self.cancel();
            };
            return self.apply_lines(op, first, last, from, cx);
        }
        let found = match c {
            'w' | 'W' => Some(word_object(t, from, c == 'W', inner, n)),
            '"' | '\'' | '`' => quote_object(t, from, c, inner),
            '(' | ')' | 'b' => bracket_object(t, from, '(', ')', inner),
            '[' | ']' => bracket_object(t, from, '[', ']', inner),
            '{' | '}' | 'B' => bracket_object(t, from, '{', '}', inner),
            '<' | '>' => bracket_object(t, from, '<', '>', inner),
            _ => None,
        };
        let Some(range) = found else {
            return self.cancel();
        };
        if self.visual() {
            self.anchor = range.start;
            self.head = if range.end > range.start {
                prev(t, range.end)
            } else {
                range.start
            };
            self.finish(false);
            return vec![self.selection(t)];
        }
        let Some(op) = self.op.take() else {
            return self.cancel();
        };
        if range.is_empty() {
            // `ci(` in `()`: nothing to take, but `c` still starts typing there.
            return match op {
                Op::Change => self.enter_insert(range.start, t.len()),
                _ => self.cancel(),
            };
        }
        self.apply(op, range.start, range.end, Kind::Exclusive, cx)
    }

    // ---- Normal mode commands -----------------------------------------------------------

    fn normal_command(&mut self, c: char, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let at = self.cursor(cx);
        let ls = line_start(t, at);
        let le = line_end(t, at);
        match c {
            'x' | 's' if le == ls => match c {
                's' => self.enter_insert(at, t.len()),
                _ => self.cancel(),
            },
            'x' | 'X' | 's' => {
                let (n, _) = self.take_count();
                let op = if c == 's' { Op::Change } else { Op::Delete };
                self.count = Some(n);
                self.op = Some(op);
                let motion = if c == 'X' {
                    Motion::Left
                } else {
                    Motion::Right
                };
                self.motion(motion, cx)
            }
            'D' | 'C' | 'Y' => {
                let op = match c {
                    'D' => Op::Delete,
                    'C' => Op::Change,
                    _ => Op::Yank,
                };
                if c == 'Y' {
                    return self.lines(op, cx);
                }
                self.op = Some(op);
                self.op_count = self.count.take();
                self.motion(Motion::LineEnd, cx)
            }
            'S' => self.lines(Op::Change, cx),
            'r' => {
                self.wait = Wait::Replace;
                Vec::new()
            }
            'p' | 'P' => self.paste(c == 'P', cx),
            'u' => {
                let (n, _) = self.take_count();
                self.finish(false);
                vec![Effect::Undo; n]
            }
            'J' => {
                let (n, _) = self.take_count();
                self.join(at, n.max(2) - 1, cx)
            }
            '~' => {
                let (n, _) = self.take_count();
                let mut end = at;
                for _ in 0..n {
                    if end < le {
                        end = next(t, end);
                    }
                }
                if end == at {
                    return self.cancel();
                }
                let text = toggle_case(&t[at..end]);
                self.finish(true);
                let after = splice(t, at..end, &text);
                let caret = if end < le { end } else { prev(t, end) };
                vec![
                    Effect::Edit {
                        range: at..end,
                        text,
                    },
                    Effect::Cursor(clamp_normal(&after, caret)),
                ]
            }
            'i' => self.enter_insert(at, t.len()),
            'a' => {
                let to = if le > ls { next(t, at).min(le) } else { at };
                self.enter_insert(to, t.len())
            }
            'I' => self.enter_insert(text_start(cx, ls), t.len()),
            'A' => self.enter_insert(le, t.len()),
            'o' | 'O' => {
                let line = &t[ls..le];
                let indent = &t[ls..first_non_blank(t, ls)];
                let prefix = match c {
                    'o' => next_item_prefix(line).unwrap_or_else(|| indent.to_owned()),
                    _ => indent.to_owned(),
                };
                let (range, text, caret) = if c == 'o' {
                    (le..le, format!("\n{prefix}"), le + 1 + prefix.len())
                } else {
                    (ls..ls, format!("{prefix}\n"), ls + prefix.len())
                };
                let len = t.len() + text.len();
                let mut effects = vec![Effect::Edit { range, text }];
                effects.extend(self.enter_insert(caret, len));
                effects
            }
            'v' | 'V' => {
                self.mode = if c == 'v' {
                    Mode::Visual
                } else {
                    Mode::VisualLine
                };
                self.anchor = at;
                self.head = at;
                self.finish(false);
                vec![self.selection(t)]
            }
            '.' => {
                let count = self.count.take();
                self.repeat(count, cx)
            }
            '*' | '#' => {
                let word = word_object(t, at, false, true, 1);
                let word = t[word].to_owned();
                if word.trim().is_empty() {
                    return self.cancel();
                }
                self.search = Some((word, c == '*'));
                self.motion(Motion::SearchNext { reverse: false }, cx)
            }
            '/' | '?' | ':' => {
                self.reset();
                self.cmdline = Some((c, String::new()));
                Vec::new()
            }
            _ => self.cancel(),
        }
    }

    fn replace_chars(&mut self, c: char, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let at = self.cursor(cx);
        let le = line_end(t, at);
        let (n, _) = self.take_count();
        if self.visual() {
            let range = self.visual_range(t);
            let text: String = t[range.clone()]
                .chars()
                .map(|x| if x == '\n' { x } else { c })
                .collect();
            self.mode = Mode::Normal;
            self.finish(false);
            return vec![
                Effect::Edit {
                    range: range.clone(),
                    text,
                },
                Effect::Cursor(range.start),
            ];
        }
        let mut end = at;
        for _ in 0..n {
            if end >= le {
                return self.cancel();
            }
            end = next(t, end);
        }
        let text: String = std::iter::repeat_n(c, n).collect();
        self.finish(true);
        let caret = at + text.len() - c.len_utf8();
        vec![
            Effect::Edit {
                range: at..end,
                text,
            },
            Effect::Cursor(caret),
        ]
    }

    fn paste(&mut self, before: bool, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let at = self.cursor(cx);
        let (n, _) = self.take_count();
        let Some(clip) = (cx.clipboard)() else {
            return self.cancel();
        };
        if clip.is_empty() {
            return self.cancel();
        }
        let linewise = match &self.register {
            Some((text, linewise)) if *text == clip => *linewise,
            _ => clip.ends_with('\n') && clip.len() > 1,
        };
        self.finish(true);
        if linewise {
            let block = clip.repeat(n);
            let ls = line_start(t, at);
            let le = line_end(t, at);
            let (range, text, first) = if before {
                (ls..ls, block, ls)
            } else if le < t.len() {
                (le + 1..le + 1, block, le + 1)
            } else {
                // After the last line, which has no line break of its own.
                let body = block.strip_suffix('\n').unwrap_or(&block);
                (le..le, format!("\n{body}"), le + 1)
            };
            let after = splice(t, range.clone(), &text);
            return vec![
                Effect::Edit { range, text },
                Effect::Cursor(clamp_normal(&after, first_non_blank(&after, first))),
            ];
        }
        let block = clip.repeat(n);
        let to = if before || line_end(t, at) == line_start(t, at) {
            at
        } else {
            next(t, at)
        };
        let after = splice(t, to..to, &block);
        let caret = prev(&after, to + block.len());
        vec![
            Effect::Edit {
                range: to..to,
                text: block,
            },
            Effect::Cursor(clamp_normal(&after, caret)),
        ]
    }

    /// Joins `times` line breaks from the caret's line on, with one space between.
    fn join(&mut self, at: usize, times: usize, cx: &Ctx) -> Vec<Effect> {
        let mut text = cx.text.to_owned();
        let mut effects = Vec::new();
        let mut caret = at;
        let mut joined = false;
        for _ in 0..times {
            let le = line_end(&text, caret);
            if le >= text.len() {
                break;
            }
            let next_start = le + 1;
            let fnb = first_non_blank(&text, next_start);
            let next_empty = fnb == line_end(&text, next_start);
            let this_ends_blank = le > line_start(&text, le) && text[..le].ends_with([' ', '\t']);
            let space = if next_empty || this_ends_blank || text[fnb..].starts_with(')') {
                ""
            } else {
                " "
            };
            effects.push(Effect::Edit {
                range: le..fnb,
                text: space.to_owned(),
            });
            text = splice(&text, le..fnb, space);
            caret = le;
            joined = true;
        }
        if !joined {
            return self.cancel();
        }
        self.finish(true);
        effects.push(Effect::Cursor(clamp_normal(&text, caret)));
        effects
    }

    // ---- Visual mode --------------------------------------------------------------------

    fn visual_range(&self, t: &str) -> Range<usize> {
        let (s, e) = if self.head < self.anchor {
            (self.head, self.anchor)
        } else {
            (self.anchor, self.head)
        };
        match self.mode {
            Mode::VisualLine => line_start(t, s)..line_end(t, e),
            _ => s..next(t, e).min(t.len()),
        }
    }

    fn selection(&self, t: &str) -> Effect {
        Effect::Select {
            range: self.visual_range(t),
            head: self.head.min(t.len()),
        }
    }

    fn visual_command(&mut self, c: char, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let range = self.visual_range(t);
        let linewise = self.mode == Mode::VisualLine;
        let (first, last) = (line_of(t, range.start), line_of(t, range.end));
        let op = match c {
            'd' | 'x' => Some(Op::Delete),
            'c' | 's' => Some(Op::Change),
            'y' => Some(Op::Yank),
            '>' => Some(Op::Indent),
            '<' => Some(Op::Outdent),
            'D' | 'X' => {
                self.mode = Mode::Normal;
                return self.apply_lines(Op::Delete, first, last, range.start, cx);
            }
            'Y' => {
                self.mode = Mode::Normal;
                return self.apply_lines(Op::Yank, first, last, range.start, cx);
            }
            _ => None,
        };
        if let Some(op) = op {
            self.mode = Mode::Normal;
            if linewise || matches!(op, Op::Indent | Op::Outdent) {
                return self.apply_lines(op, first, last, range.start, cx);
            }
            if range.is_empty() {
                return self.cancel();
            }
            return self.apply(op, range.start, range.end, Kind::Exclusive, cx);
        }
        match c {
            'o' => {
                std::mem::swap(&mut self.anchor, &mut self.head);
                self.finish(false);
                vec![self.selection(t)]
            }
            'v' | 'V' => {
                let to = if c == 'v' {
                    Mode::Visual
                } else {
                    Mode::VisualLine
                };
                self.finish(false);
                if self.mode == to {
                    self.mode = Mode::Normal;
                    return vec![Effect::Cursor(clamp_normal(t, self.head))];
                }
                self.mode = to;
                vec![self.selection(t)]
            }
            'p' | 'P' => {
                let Some(clip) = (cx.clipboard)() else {
                    return self.cancel();
                };
                self.mode = Mode::Normal;
                self.finish(false);
                let after = splice(t, range.clone(), &clip);
                let caret = prev(&after, range.start + clip.len()).max(range.start);
                vec![
                    Effect::Edit { range, text: clip },
                    Effect::Cursor(clamp_normal(&after, caret)),
                ]
            }
            'J' => {
                self.mode = Mode::Normal;
                self.join(range.start, (last - first).max(1), cx)
            }
            '~' | 'u' | 'U' => {
                let text = match c {
                    '~' => toggle_case(&t[range.clone()]),
                    'u' => t[range.clone()].to_lowercase(),
                    _ => t[range.clone()].to_uppercase(),
                };
                self.mode = Mode::Normal;
                self.finish(false);
                let after = splice(t, range.clone(), &text);
                vec![
                    Effect::Edit {
                        range: range.clone(),
                        text,
                    },
                    Effect::Cursor(clamp_normal(&after, range.start)),
                ]
            }
            'r' => {
                self.wait = Wait::Replace;
                Vec::new()
            }
            'I' | 'A' => {
                let at = if c == 'I' { range.start } else { range.end };
                self.mode = Mode::Normal;
                self.enter_insert(at, t.len())
            }
            _ => self.cancel(),
        }
    }

    // ---- `.` ----------------------------------------------------------------------------

    /// Repeats the last change `count` times, played against a copy of the text so each key
    /// sees what the one before it did.
    fn repeat(&mut self, count: Option<usize>, cx: &Ctx) -> Vec<Effect> {
        let Some(change) = self.last_change.clone() else {
            return self.cancel();
        };
        self.reset();
        let mut text = cx.text.to_owned();
        let mut selection = cx.selection.clone();
        let mut effects = Vec::new();
        self.replaying = true;
        for _ in 0..count.unwrap_or(1).min(1_000) {
            for key in &change.keys {
                let step = {
                    let cx = Ctx {
                        text: &text,
                        selection: selection.clone(),
                        clipboard: cx.clipboard,
                        page_lines: cx.page_lines,
                        page_start: cx.page_start,
                        page: None,
                    };
                    self.command(key, &cx)
                };
                apply(&mut text, &mut selection, &step);
                effects.extend(step);
            }
            if self.mode == Mode::Insert {
                if let Some(typed) = &change.inserted {
                    let at = selection.start;
                    let edit = vec![Effect::Edit {
                        range: at..at,
                        text: typed.clone(),
                    }];
                    apply(&mut text, &mut selection, &edit);
                    effects.extend(edit);
                }
                let step = {
                    let cx = Ctx {
                        text: &text,
                        selection: selection.clone(),
                        clipboard: cx.clipboard,
                        page_lines: cx.page_lines,
                        page_start: cx.page_start,
                        page: None,
                    };
                    self.escape_insert(&cx)
                };
                apply(&mut text, &mut selection, &step);
                effects.extend(step);
            }
        }
        self.replaying = false;
        self.reset();
        effects
    }

    // ---- the command line ---------------------------------------------------------------

    fn cmdline_key(&mut self, key: &Key, cx: &Ctx) -> Vec<Effect> {
        let Some((kind, mut text)) = self.cmdline.take() else {
            return Vec::new();
        };
        if key.is_escape() {
            return Vec::new();
        }
        match key.name.as_str() {
            "backspace" => {
                if text.pop().is_some() {
                    self.cmdline = Some((kind, text));
                }
                return Vec::new();
            }
            "enter" => {}
            _ => {
                if let Some(c) = key.ch
                    && !key.ctrl
                {
                    text.push(c);
                }
                self.cmdline = Some((kind, text));
                return Vec::new();
            }
        }
        match kind {
            '/' | '?' => {
                if !text.is_empty() {
                    self.search = Some((text, kind == '/'));
                } else if let Some((_, forward)) = self.search.as_mut() {
                    *forward = kind == '/';
                }
                self.motion(Motion::SearchNext { reverse: false }, cx)
            }
            _ => match text.trim() {
                "w" => vec![Effect::Save],
                "q" | "q!" | "wq" | "x" => vec![Effect::Save, Effect::Close],
                line => match line.parse::<usize>() {
                    Ok(n) => {
                        self.count = Some(n.max(1));
                        self.motion(Motion::FileEnd, cx)
                    }
                    Err(_) => Vec::new(),
                },
            },
        }
    }
}

fn operator(c: char) -> Option<Op> {
    match c {
        'd' => Some(Op::Delete),
        'c' => Some(Op::Change),
        'y' => Some(Op::Yank),
        '>' => Some(Op::Indent),
        '<' => Some(Op::Outdent),
        _ => None,
    }
}

/// Applies effects to a copy of the text, as the editor would (for `.`).
fn apply(text: &mut String, selection: &mut Range<usize>, effects: &[Effect]) {
    for effect in effects {
        match effect {
            Effect::Edit { range, text: with } => {
                text.replace_range(range.clone(), with);
                let end = range.start + with.len();
                *selection = end..end;
            }
            Effect::Cursor(at) => *selection = *at..*at,
            Effect::Select { range, .. } => *selection = range.clone(),
            _ => {}
        }
    }
}

fn splice(t: &str, range: Range<usize>, with: &str) -> String {
    let mut out = String::with_capacity(t.len() - range.len() + with.len());
    out.push_str(&t[..range.start]);
    out.push_str(with);
    out.push_str(&t[range.end..]);
    out
}

fn toggle_case(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            if c.is_uppercase() {
                c.to_lowercase().collect::<Vec<_>>()
            } else {
                c.to_uppercase().collect::<Vec<_>>()
            }
        })
        .collect()
}

// ---- text ---------------------------------------------------------------------------------

fn ch(t: &str, i: usize) -> Option<char> {
    t.get(i..)?.chars().next()
}

fn next(t: &str, i: usize) -> usize {
    ch(t, i).map_or(t.len(), |c| i + c.len_utf8())
}

fn prev(t: &str, i: usize) -> usize {
    t[..i.min(t.len())]
        .chars()
        .next_back()
        .map_or(0, |c| i - c.len_utf8())
}

fn line_start(t: &str, i: usize) -> usize {
    t[..i.min(t.len())].rfind('\n').map_or(0, |n| n + 1)
}

fn line_end(t: &str, i: usize) -> usize {
    let i = i.min(t.len());
    t[i..].find('\n').map_or(t.len(), |n| i + n)
}

fn line_of(t: &str, i: usize) -> usize {
    t.as_bytes()[..i.min(t.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
}

/// The start of line `n` (0-based), or of the last line.
fn line_start_at(t: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    t.match_indices('\n')
        .nth(n - 1)
        .map_or_else(|| line_start(t, t.len()), |(i, _)| i + 1)
}

/// The first caret stop of the line holding `at`: on the page the start of its block marker
/// (`Ctx::page`), else the line's start.
fn first_stop(cx: &Ctx, at: usize) -> usize {
    cx.page.map_or_else(|| line_start(cx.text, at), |page| page(at).0)
}

/// Where the text of the line holding `at` starts: on the page after its block marker
/// (`Ctx::page`), else at its first non-blank.
fn text_start(cx: &Ctx, at: usize) -> usize {
    cx.page.map_or_else(|| first_non_blank(cx.text, line_start(cx.text, at)), |page| page(at).1)
}

fn first_non_blank(t: &str, line_start: usize) -> usize {
    let end = line_end(t, line_start);
    let line = &t[line_start..end];
    line_start + line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn is_blank_line(t: &str, n: usize) -> bool {
    let s = line_start_at(t, n);
    t[s..line_end(t, s)].trim().is_empty()
}

/// Normal mode's caret: on a character, never on a line's end unless the line is empty.
fn clamp_normal(t: &str, i: usize) -> usize {
    let i = i.min(t.len());
    let (ls, le) = (line_start(t, i), line_end(t, i));
    if i >= le && le > ls { prev(t, le) } else { i }
}

fn column(t: &str, i: usize) -> usize {
    t[line_start(t, i)..i].chars().count()
}

/// The column of `at` for vertical motions: on the page, characters after where its line's text
/// starts (0 inside the marker); else characters after the line's start.
fn page_column(cx: &Ctx, at: usize) -> usize {
    match cx.page {
        Some(_) => {
            let start = text_start(cx, at).min(at);
            cx.text[start..at].chars().count()
        }
        None => column(cx.text, at),
    }
}

/// The offset `col` columns ([`page_column`]) into the line starting at `ls`.
fn to_page_column(cx: &Ctx, ls: usize, col: usize) -> usize {
    let from = if cx.page.is_some() { text_start(cx, ls) } else { ls };
    to_column(cx.text, from, col)
}

/// The offset `col` characters into the line starting at `ls`, on its last character at most.
fn to_column(t: &str, ls: usize, col: usize) -> usize {
    let le = line_end(t, ls);
    let mut i = ls;
    for _ in 0..col {
        let n = next(t, i);
        if n >= le {
            break;
        }
        i = n;
    }
    i
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Blank,
    Word,
    Punct,
}

fn class(c: char, big: bool) -> Class {
    if c.is_whitespace() {
        Class::Blank
    } else if big || c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

fn class_at(t: &str, i: usize, big: bool) -> Class {
    ch(t, i).map_or(Class::Blank, |c| class(c, big))
}

/// An empty line counts as a word of its own.
fn empty_line_at(t: &str, i: usize) -> bool {
    ch(t, i) == Some('\n') && (i == 0 || ch(t, prev(t, i)) == Some('\n'))
}

fn word_start(t: &str, from: usize, big: bool) -> usize {
    let n = t.len();
    let mut i = from;
    if i >= n {
        return n;
    }
    let start = class_at(t, i, big);
    if start != Class::Blank {
        while i < n && class_at(t, i, big) == start {
            i = next(t, i);
        }
    } else if empty_line_at(t, i) {
        i = next(t, i);
    }
    while i < n && class_at(t, i, big) == Class::Blank {
        if empty_line_at(t, i) {
            return i;
        }
        i = next(t, i);
    }
    i
}

fn word_end(t: &str, from: usize, big: bool) -> usize {
    let n = t.len();
    let mut i = next(t, from);
    while i < n && class_at(t, i, big) == Class::Blank {
        i = next(t, i);
    }
    if i >= n {
        return prev(t, n);
    }
    let c = class_at(t, i, big);
    while next(t, i) < n && class_at(t, next(t, i), big) == c {
        i = next(t, i);
    }
    i
}

fn word_back(t: &str, from: usize, big: bool) -> usize {
    if from == 0 {
        return 0;
    }
    let mut i = prev(t, from);
    while i > 0 && class_at(t, i, big) == Class::Blank {
        if empty_line_at(t, i) {
            return i;
        }
        i = prev(t, i);
    }
    let c = class_at(t, i, big);
    while i > 0 && class_at(t, prev(t, i), big) == c && c != Class::Blank {
        i = prev(t, i);
    }
    i
}

fn find_in_line(
    t: &str,
    from: usize,
    c: char,
    forward: bool,
    till: bool,
    n: usize,
) -> Option<usize> {
    let (ls, le) = (line_start(t, from), line_end(t, from));
    let mut at = from;
    for _ in 0..n {
        at = if forward {
            let start = next(t, at).min(le);
            start + t[start..le].find(c)?
        } else {
            ls + t[ls..at].rfind(c)?
        };
    }
    Some(match (till, forward) {
        (false, _) => at,
        (true, true) => prev(t, at),
        (true, false) => next(t, at),
    })
}

fn matching_bracket(t: &str, from: usize) -> Option<usize> {
    let le = line_end(t, from);
    let (at, open) = t[from..le]
        .char_indices()
        .find(|(_, c)| "()[]{}".contains(*c))
        .map(|(i, c)| (from + i, c))?;
    let (pair, forward) = match open {
        '(' => (')', true),
        '[' => (']', true),
        '{' => ('}', true),
        ')' => ('(', false),
        ']' => ('[', false),
        _ => ('{', false),
    };
    let mut depth = 0usize;
    if forward {
        for (i, c) in t[at..].char_indices() {
            if c == open {
                depth += 1;
            } else if c == pair {
                depth -= 1;
                if depth == 0 {
                    return Some(at + i);
                }
            }
        }
    } else {
        for (i, c) in t[..=at].char_indices().rev() {
            if c == open {
                depth += 1;
            } else if c == pair {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

/// The next match of `pattern` after (or before) `from`, wrapping around, at or past `start`.
/// Case is ignored unless the pattern has a capital (smartcase).
fn search(t: &str, pattern: &str, from: usize, forward: bool, start: usize) -> Option<usize> {
    if pattern.is_empty() {
        return None;
    }
    let fold = !pattern.chars().any(char::is_uppercase);
    let haystack = if fold {
        t.to_ascii_lowercase()
    } else {
        t.to_owned()
    };
    let needle = if fold {
        pattern.to_ascii_lowercase()
    } else {
        pattern.to_owned()
    };
    let hits = |range: Range<usize>| -> Vec<usize> {
        haystack[range.clone()]
            .match_indices(&needle)
            .map(|(i, _)| range.start + i)
            .filter(|i| t.is_char_boundary(*i))
            .collect()
    };
    let start = start.min(t.len());
    if forward {
        let after = next(t, from).max(start);
        hits(after..t.len())
            .first()
            .copied()
            .or_else(|| hits(start..t.len()).first().copied())
    } else {
        hits(start..from.max(start))
            .last()
            .copied()
            .or_else(|| hits(start..t.len()).last().copied())
    }
}

/// What `o` opens a line under a list item or quote line with: the next item's marker (the next
/// number, an open task box) or the same `>`s. `None` for any other line, and for an empty item.
fn next_item_prefix(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let bullet_len = if rest.starts_with(['-', '*', '+']) {
        1
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let delim = rest.as_bytes().get(digits);
        if (1..=9).contains(&digits) && matches!(delim, Some(b'.' | b')')) {
            digits + 1
        } else {
            0
        }
    };
    let after = &rest[bullet_len..];
    if bullet_len > 0 && after.starts_with(' ') {
        let tail = &after[1..];
        let task = matches!(tail.get(..3), Some("[ ]" | "[x]" | "[X]"))
            && (tail.len() == 3 || tail[3..].starts_with(' '));
        let text = if task { &tail[3..] } else { tail };
        if text.trim().is_empty() {
            return None;
        }
        let bullet = &rest[..bullet_len];
        let bullet = match bullet.strip_suffix(['.', ')']) {
            Some(n) => format!(
                "{}{}",
                n.parse::<u32>().unwrap_or(0) + 1,
                &bullet[n.len()..]
            ),
            None => bullet.to_owned(),
        };
        let task = if task { "[ ] " } else { "" };
        return Some(format!("{}{bullet} {task}", " ".repeat(indent)));
    }
    let quote = line.len() - line.trim_start_matches(['>', ' ']).len();
    (quote > 0 && line.trim_start().starts_with('>') && !line[quote..].trim().is_empty())
        .then(|| line[..quote].to_owned())
}

fn word_object(t: &str, from: usize, big: bool, inner: bool, n: usize) -> Range<usize> {
    let le = line_end(t, from);
    let ls = line_start(t, from);
    if from >= le {
        return from..from;
    }
    let run = |at: usize| -> Range<usize> {
        let c = class_at(t, at, big);
        let mut s = at;
        while s > ls && class_at(t, prev(t, s), big) == c {
            s = prev(t, s);
        }
        let mut e = next(t, at);
        while e < le && class_at(t, e, big) == c {
            e = next(t, e);
        }
        s..e
    };
    let first = run(from);
    let mut end = first.end;
    let mut start = first.start;
    // Each further count takes the next run (a word or the blanks between).
    for _ in 1..n {
        if end >= le {
            break;
        }
        end = run(end).end;
    }
    if !inner {
        if end < le && class_at(t, end, big) == Class::Blank {
            end = run(end).end;
        } else if class_at(t, first.start, big) != Class::Blank {
            while start > ls && class_at(t, prev(t, start), big) == Class::Blank {
                start = prev(t, start);
            }
        }
    }
    start..end
}

fn quote_object(t: &str, from: usize, q: char, inner: bool) -> Option<Range<usize>> {
    let (ls, le) = (line_start(t, from), line_end(t, from));
    let quotes: Vec<usize> = t[ls..le]
        .char_indices()
        .filter(|(i, c)| *c == q && (*i == 0 || !t[ls..ls + i].ends_with('\\')))
        .map(|(i, _)| ls + i)
        .collect();
    let pairs = quotes.as_chunks::<2>().0;
    let &[open, close] = pairs
        .iter()
        .find(|[open, close]| *open <= from && from <= *close)
        .or_else(|| pairs.iter().find(|[open, _]| *open > from))?;
    Some(if inner {
        open + q.len_utf8()..close
    } else {
        open..close + q.len_utf8()
    })
}

fn bracket_object(
    t: &str,
    from: usize,
    open: char,
    close: char,
    inner: bool,
) -> Option<Range<usize>> {
    // The open bracket that encloses the caret (or that it's on).
    let mut depth = 0usize;
    let mut start = None;
    let upto = if ch(t, from) == Some(open) {
        next(t, from)
    } else {
        from
    };
    for (i, c) in t[..upto].char_indices().rev() {
        if c == close && i != from {
            depth += 1;
        } else if c == open {
            if depth == 0 {
                start = Some(i);
                break;
            }
            depth -= 1;
        }
    }
    let start = start?;
    let mut depth = 0usize;
    let mut end = None;
    for (i, c) in t[start..].char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                end = Some(start + i);
                break;
            }
        }
    }
    let end = end?;
    Some(if inner {
        start + 1..end
    } else {
        start..end + 1
    })
}

/// The lines of the paragraph (or run of blank lines) around `from`; `ap` adds the blank lines
/// after it, or before it at the end.
fn paragraph_lines(t: &str, from: usize, inner: bool) -> (usize, usize) {
    let line = line_of(t, from);
    let last = line_of(t, t.len());
    let blank = is_blank_line(t, line);
    let mut first = line;
    while first > 0 && is_blank_line(t, first - 1) == blank {
        first -= 1;
    }
    let mut end = line;
    while end < last && is_blank_line(t, end + 1) == blank {
        end += 1;
    }
    if !inner {
        if end < last && !blank {
            while end < last && is_blank_line(t, end + 1) {
                end += 1;
            }
        } else if !blank {
            while first > 0 && is_blank_line(t, first - 1) {
                first -= 1;
            }
        }
    }
    (first, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The page's caret stops for a line (`Ctx::page`): the marker's start and the text's.
    type Stops = fn(&str, usize) -> (usize, usize);

    /// Runs `keys` on `text`, where `|` marks the caret. Returns the text with `|` at the caret
    /// (or `[` `]` around a selection) after applying every effect as the page would.
    struct Page {
        text: String,
        selection: Range<usize>,
        vim: Vim,
        clipboard: RefCell<Option<String>>,
        undo: Vec<String>,
        /// The page's caret stops for a line (`Ctx::page`), from the text; `None` is source.
        page: Option<Stops>,
    }

    impl Page {
        fn new(marked: &str) -> Self {
            let at = marked.find('|').expect("a caret");
            Page {
                text: marked.replacen('|', "", 1),
                selection: at..at,
                vim: Vim::new(),
                clipboard: RefCell::new(None),
                undo: Vec::new(),
                page: None,
            }
        }

        fn keys(&mut self, keys: &str) -> &mut Self {
            for key in parse(keys) {
                let clip = self.clipboard.borrow().clone();
                let read = move || clip.clone();
                let effects = {
                    let text = &self.text;
                    let page = self.page.map(|f| move |at: usize| f(text, at));
                    let cx = Ctx {
                        text,
                        selection: self.selection.clone(),
                        clipboard: &read,
                        page_lines: 20,
                        page_start: 0,
                        page: page.as_ref().map(|p| p as &dyn Fn(usize) -> (usize, usize)),
                    };
                    self.vim.key(&key, &cx)
                };
                match effects {
                    None => {
                        // Typing in Insert mode.
                        let c = key.ch.expect("typed text");
                        let at = self.selection.start;
                        self.text.insert(at, c);
                        let at = at + c.len_utf8();
                        self.selection = at..at;
                    }
                    Some(effects) => {
                        for effect in effects {
                            match &effect {
                                Effect::Edit { .. } => self.undo.push(self.text.clone()),
                                Effect::Clipboard(text) => {
                                    *self.clipboard.borrow_mut() = Some(text.clone())
                                }
                                Effect::Undo => {
                                    if let Some(old) = self.undo.pop() {
                                        self.text = old;
                                        self.selection = 0..0;
                                    }
                                }
                                _ => {}
                            }
                            apply(&mut self.text, &mut self.selection, &[effect]);
                        }
                    }
                }
            }
            self
        }

        fn shown(&self) -> String {
            let mut out = self.text.clone();
            if self.selection.is_empty() {
                out.insert(self.selection.start, '|');
            } else {
                out.insert(self.selection.end, ']');
                out.insert(self.selection.start, '[');
            }
            out
        }
    }

    /// `"dw<esc>"`: one key per character, `<name>` for named keys, `<c-x>` for Ctrl.
    fn parse(keys: &str) -> Vec<Key> {
        let mut out = Vec::new();
        let mut chars = keys.chars();
        while let Some(c) = chars.next() {
            if c == '<' {
                let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
                out.push(match name.strip_prefix("c-") {
                    Some(k) => Key::ctrl(k.chars().next().unwrap()),
                    None if name == "lt" => Key::char('<'),
                    None if name == "esc" => Key::named("escape"),
                    None => Key::named(&name),
                });
            } else {
                out.push(Key::char(c));
            }
        }
        out
    }

    fn run(marked: &str, keys: &str) -> String {
        Page::new(marked).keys(keys).shown()
    }

    #[test]
    fn motions_land_where_vim_puts_them() {
        assert_eq!(run("|one two-three  four", "w"), "one |two-three  four");
        assert_eq!(run("|one two-three  four", "ww"), "one two|-three  four");
        assert_eq!(run("|one two-three  four", "2W"), "one two-three  |four");
        assert_eq!(run("|one two-three", "e"), "on|e two-three");
        assert_eq!(run("one two-thre|e", "b"), "one two-|three");
        assert_eq!(run("one two-thre|e", "B"), "one |two-three");
        assert_eq!(run("  in|dented", "0"), "|  indented");
        assert_eq!(run("  in|dented", "^"), "  |indented");
        assert_eq!(run("a|bc\ndef", "$"), "ab|c\ndef");
        assert_eq!(
            run("a|bc\nd", "j"),
            "abc\n|d",
            "short line: the last character"
        );
        assert_eq!(
            run("a|bc\nd\nefg", "jj"),
            "abc\nd\ne|fg",
            "the column comes back"
        );
        assert_eq!(run("one\n|two\nthree", "G"), "one\ntwo\n|three");
        assert_eq!(run("one\ntwo\nthr|ee", "gg"), "|one\ntwo\nthree");
        assert_eq!(run("one\ntwo\n|three", "2G"), "one\n|two\nthree");
        assert_eq!(run("|a, b, c", "f,;"), "a, b|, c");
        assert_eq!(run("|a, b, c", "t,;"), "a, |b, c");
        assert_eq!(run("a, b, |c", "F,"), "a, b|, c");
        assert_eq!(run("|f(a(b)c)", "%"), "f(a(b)c|)");
        assert_eq!(run("|one\ntwo\n\nthree", "}"), "one\ntwo\n|\nthree");
        assert_eq!(run("one\n\n|two", "{"), "one\n|\ntwo");
        assert_eq!(
            run("|one\n\ntwo", "w"),
            "one\n|\ntwo",
            "an empty line is a word"
        );
    }

    #[test]
    fn operators_take_what_their_motion_spans() {
        assert_eq!(run("|one two three", "dw"), "|two three");
        assert_eq!(run("|one two three", "d2w"), "|three");
        assert_eq!(run("|one two three", "2dw"), "|three");
        assert_eq!(
            run("one |two\nnext", "dw"),
            "one| \nnext",
            "dw stops at the line's end"
        );
        assert_eq!(run("|one two", "cwONE<esc>"), "ON|E two", "cw is ce");
        assert_eq!(run("one t|wo three", "diw"), "one | three");
        assert_eq!(run("one t|wo three", "daw"), "one |three");
        assert_eq!(
            run("say \"he|llo\" now", "ci\"bye<esc>"),
            "say \"by|e\" now"
        );
        assert_eq!(run("say \"he|llo\" now", "da\""), "say | now");
        assert_eq!(run("f(a, (b|), c)", "di("), "f(a, (|), c)");
        assert_eq!(run("f(a, (b), |c)", "ci(x<esc>"), "f(|x)");
        assert_eq!(run("a|bc def", "d$"), "|a");
        assert_eq!(run("ab|c def", "D"), "a|b");
        assert_eq!(run("ab|c def", "Cxyz<esc>"), "abxy|z");
        assert_eq!(run("|abc", "x"), "|bc");
        assert_eq!(run("ab|c", "x"), "a|b");
        assert_eq!(run("a|bc", "3x"), "|a");
        assert_eq!(run("ab|c", "X"), "a|c");
        assert_eq!(run("ab|c", "rZ"), "ab|Z");
        assert_eq!(run("|abc", "3~"), "AB|C");
    }

    #[test]
    fn whole_lines() {
        assert_eq!(run("one\n|two\nthree", "dd"), "one\n|three");
        assert_eq!(
            run("one\ntwo\n|three", "dd"),
            "one\n|two",
            "the last line takes its break"
        );
        assert_eq!(run("|one\ntwo\nthree", "2dd"), "|three");
        assert_eq!(run("one\n|two\nthree", "dj"), "|one");
        assert_eq!(
            run("one\n  t|wo\nthree", "ccnew<esc>"),
            "one\n  ne|w\nthree"
        );
        assert_eq!(run("|one\ntwo", "yyp"), "one\n|one\ntwo");
        assert_eq!(run("one\n|two", "yyP"), "one\n|two\ntwo");
        assert_eq!(run("one\n|two", "ddP"), "|two\none");
        assert_eq!(run("|a\nb\n\nc\nd", "dap"), "|c\nd");
        assert_eq!(run("- it|em", ">>"), "  |- item");
        assert_eq!(run("    it|em", "<lt><lt>"), "  |item");
        assert_eq!(run("|one\n  two\nthree", "3J"), "one two| three");
    }

    #[test]
    fn exclusive_motions_across_lines_stop_at_the_line_before() {
        // From the first column it's whole lines (`:help o_v`).
        assert_eq!(run("|one\ntwo\n\nthree", "d}"), "|\nthree");
        assert_eq!(run("o|ne\ntwo\n\nthree", "d}"), "|o\n\nthree");
    }

    #[test]
    fn insert_mode_and_its_ways_in() {
        assert_eq!(run("a|bc", "ix<esc>"), "a|xbc");
        assert_eq!(run("a|bc", "ax<esc>"), "ab|xc");
        assert_eq!(run("  a|bc", "Ix<esc>"), "  |xabc");
        assert_eq!(run("a|bc", "Ax<esc>"), "abc|x");
        assert_eq!(run("a|bc", "sx<esc>"), "a|xc");
        assert_eq!(run("one|\ntwo", "Snew<esc>"), "ne|w\ntwo");
        assert_eq!(run("  on|e", "onew<esc>"), "  one\n  ne|w");
        assert_eq!(
            run("- on|e", "onew<esc>"),
            "- one\n- ne|w",
            "o continues a list"
        );
        assert_eq!(run("on|e", "Onew<esc>"), "ne|w\none");
    }

    #[test]
    fn dot_repeats_the_last_change() {
        assert_eq!(run("|one two three four", "dw."), "|three four");
        assert_eq!(run("|a\nb\nc\nd", "dd2."), "|d");
        assert_eq!(run("|one one one", "cwtwo<esc>w."), "two tw|o one");
        assert_eq!(run("|x\ny", "A;<esc>j."), "x;\ny|;");
        assert_eq!(run("|a b", "x."), "|b");
    }

    #[test]
    fn visual_mode() {
        assert_eq!(run("|one two", "vel"), "[one ]two");
        assert_eq!(run("|one two", "veld"), "|two");
        assert_eq!(run("one |two three", "viwd"), "one | three");
        assert_eq!(run("one\n|two\nthree", "Vjd"), "|one");
        assert_eq!(
            run("|one two", "veywvep"),
            "one on|e",
            "pasting over a selection"
        );
        assert_eq!(run("|ab", "vlU"), "|AB");
        assert_eq!(run("|one two", "veo"), "[one] two");
        assert_eq!(run("|one two", "ve<esc>"), "on|e two");
        assert_eq!(run("|a\nb", "Vj>"), "  |a\n  b");
    }

    #[test]
    fn undo_redo_and_paste() {
        assert_eq!(run("|one two", "dwu"), "|one two");
        assert_eq!(run("|one two", "yw$p"), "one twoone| ");
        assert_eq!(run("|one two", "dwP"), "one| two");
    }

    #[test]
    fn gd_follows_the_link_under_the_caret() {
        let mut page = Page::new("see [w|ork](x.md)");
        page.keys("g");
        let clip = || None;
        let cx = Ctx {
            text: "see [work](x.md)",
            selection: 6..6,
            clipboard: &clip,
            page_lines: 20,
            page_start: 0,
            page: None,
        };
        assert_eq!(
            page.vim.key(&Key::char('d'), &cx),
            Some(vec![Effect::FollowLink])
        );
        page.keys("g");
        assert_eq!(
            page.vim.key(&Key::char('D'), &cx),
            Some(vec![Effect::FollowLinkInNewWindow]),
            "gD: the same link, in a new window"
        );
        assert_eq!(
            run("a|b", "gdx"),
            "|a",
            "nothing else happens: then x deletes"
        );
    }

    #[test]
    fn search_and_the_command_line() {
        assert_eq!(run("|one two one", "/one<enter>"), "one two |one");
        assert_eq!(run("|one two one", "/one<enter>n"), "|one two one", "wraps");
        assert_eq!(run("one two |one", "?two<enter>"), "one |two one");
        assert_eq!(
            run("|One one", "/ONE<enter>"),
            "|One one",
            "a capital: exact case"
        );
        assert_eq!(run("|one two one", "*"), "one two |one");
        assert_eq!(run("a\nb\n|c", ":1<enter>"), "|a\nb\nc");
        let mut page = Page::new("|a");
        page.keys(":wq");
        assert_eq!(page.vim.status().as_deref(), Some(":wq"));
        let clip = || None;
        let cx = Ctx {
            text: "a",
            selection: 0..0,
            clipboard: &clip,
            page_lines: 20,
            page_start: 0,
            page: None,
        };
        assert_eq!(
            page.vim.key(&Key::named("enter"), &cx),
            Some(vec![Effect::Save, Effect::Close])
        );
    }

    #[test]
    fn gg_goes_to_the_page_start_and_k_there_opens_the_frontmatter() {
        let text = "---\nid: one\n---\n\nfirst\nsecond";
        let start = text.find("first").unwrap();
        let clip = || None;
        let cx = |at: usize| Ctx {
            text,
            selection: at..at,
            clipboard: &clip,
            page_lines: 20,
            page_start: start,
            page: None,
        };
        let mut vim = Vim::new();
        vim.key(&Key::char('g'), &cx(text.len() - 1));
        assert_eq!(
            vim.key(&Key::char('g'), &cx(text.len() - 1)),
            Some(vec![Effect::Cursor(start)]),
            "the page's first line, not the frontmatter's"
        );
        assert_eq!(
            vim.key(&Key::char('k'), &cx(start + 2)),
            Some(vec![Effect::RowUp]),
            "the editor's ↑, which opens the fold"
        );
        // Further down, and with nothing folded, `k` is Vim's own.
        assert_eq!(
            vim.key(&Key::char('k'), &cx(text.len() - 1)),
            Some(vec![Effect::Cursor(start + 4)])
        );
    }

    #[test]
    fn search_never_finds_a_match_before_the_page_start() {
        let text = "---\nid: one\n---\n\none two";
        let start = text.find("\n\n").unwrap() + 2;
        assert_eq!(search(text, "one", start, true, start), Some(start), "wraps to the page's");
        assert_eq!(search(text, "one", start, false, start), Some(start));
        assert_eq!(search(text, "id", start, true, start), None);
    }

    #[test]
    fn o_continues_lists_numbers_tasks_and_quotes() {
        assert_eq!(run("- o|ne", "oa"), "- one\n- a|");
        assert_eq!(run("9. n|ine", "oa"), "9. nine\n10. a|");
        assert_eq!(run("- [x] d|one", "oa"), "- [x] done\n- [ ] a|", "the next task starts open");
        assert_eq!(run("> q|uoted", "oa"), "> quoted\n> a|");
        assert_eq!(run("  pl|ain", "oa"), "  plain\n  a|", "the line's indent");
        assert_eq!(next_item_prefix("- "), None, "an empty item");
        assert_eq!(next_item_prefix("-dash"), None, "not a list without the space");
        assert_eq!(next_item_prefix("2024. A year"), Some("2025. ".into()));
    }

    #[test]
    fn space_is_the_leader() {
        let mut page = Page::new("|abc");
        page.keys(" ");
        assert_eq!(page.vim.status().as_deref(), Some("␣"));
        let clip = || None;
        let cx = Ctx {
            text: "abc",
            selection: 0..0,
            clipboard: &clip,
            page_lines: 20,
            page_start: 0,
            page: None,
        };
        let leads = [
            (' ', Leader::FindFile),
            ('/', Leader::SearchText),
            ('e', Leader::Files),
            ('o', Leader::Outline),
            ('a', Leader::Ask),
            ('t', Leader::Today),
            ('h', Leader::History),
            ('n', Leader::NewNote),
        ];
        for (key, leader) in leads {
            assert_eq!(
                page.vim.key(&Key::char(key), &cx),
                Some(vec![Effect::Leader(leader)]),
                "Space {key}"
            );
            page.keys(" ");
        }
        page.keys("<esc>");
        // Anything else after the leader does nothing, and the caret stays.
        assert_eq!(run("a|bc", " x"), "a|bc");
        // With an operator pending, Space is still a motion.
        assert_eq!(run("|abc", "d "), "|bc");
    }

    #[test]
    fn counts_pending_keys_and_escape() {
        let mut page = Page::new("|abc");
        page.keys("2d");
        assert_eq!(page.vim.status().as_deref(), Some("2d"));
        page.keys("<esc>");
        assert_eq!(page.vim.status(), None);
        assert_eq!(page.shown(), "|abc");
        assert_eq!(run("|a\nb\nc\nd", "3j"), "a\nb\nc\n|d");
        assert_eq!(run("|abc", "dq"), "|abc", "an unknown motion cancels");
    }

    #[test]
    fn unicode_stays_on_character_boundaries() {
        assert_eq!(run("|héllo wörld", "w"), "héllo |wörld");
        assert_eq!(run("hé|llo", "x"), "hé|lo");
        assert_eq!(run("|日本語", "lx"), "日|語");
        assert_eq!(run("|日本語", "$"), "日本|語");
    }

    /// The page's caret stops on a line of Markdown, as the editor gives them (W10): its block
    /// marker's start (a bullet, a number with its task box, `#`s, the innermost `>`) and where
    /// its text starts; indentation and outer `>`s are no stop.
    fn markdown_page(t: &str, at: usize) -> (usize, usize) {
        let ls = line_start(t, at);
        let line = &t.as_bytes()[ls..line_end(t, at)];
        // Past indentation and quote markers, the innermost `>` remembered.
        let (mut i, mut quote) = (0, None);
        loop {
            while line.get(i) == Some(&b' ') {
                i += 1;
            }
            if line.get(i) != Some(&b'>') {
                break;
            }
            quote = Some(i);
            i += 1 + usize::from(line.get(i + 1) == Some(&b' '));
        }
        let rest = &line[i..];
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let len = if matches!(rest.first(), Some(b'-' | b'*' | b'+')) && rest.get(1) == Some(&b' ') {
            let task = [b"[ ] ", b"[x] ", b"[X] "].iter().any(|b| rest[2..].starts_with(*b));
            2 + if task { 4 } else { 0 }
        } else if digits > 0 && matches!(rest.get(digits), Some(b'.' | b')')) && rest.get(digits + 1) == Some(&b' ') {
            digits + 2
        } else if rest.first() == Some(&b'#') {
            rest.iter().take_while(|&&b| b == b'#').count() + 1
        } else {
            return quote.map_or((ls + i, ls + i), |q| (ls + q, ls + i));
        };
        (ls + i, ls + (i + len).min(line.len()))
    }

    fn run_on_page(marked: &str, keys: &str) -> String {
        let mut page = Page::new(marked);
        page.page = Some(markdown_page);
        page.keys(keys).shown()
    }

    #[test]
    fn on_the_page_0_goes_to_the_marker_and_caret_and_i_to_the_text() {
        assert_eq!(run_on_page("- [ ] pa|ck", "0"), "|- [ ] pack");
        assert_eq!(run_on_page("  - [ ] pa|ck", "0"), "  |- [ ] pack", "indentation is no stop");
        assert_eq!(run_on_page("- [ ] pa|ck", "^"), "- [ ] |pack");
        assert_eq!(run_on_page("## Ti|tle", "^"), "## |Title");
        assert_eq!(run_on_page("> > q|uote", "0"), "> |> quote");
        assert_eq!(run_on_page("- [ ] pa|ck", "<home>"), "- [ ] |pack", "Home: the text, as outside Vim");
        assert_eq!(run_on_page("1. o|ne", "Ix<esc>"), "1. |xone");
        // `h` walks into the marker and stops at its start.
        assert_eq!(run_on_page("  - p|ack", "hh"), "  -| pack");
        assert_eq!(run_on_page("  - p|ack", "9h"), "  |- pack");
        // In source (no page), Vim's own: the line's first column and first non-blank.
        assert_eq!(run("  - [ ] pa|ck", "0"), "|  - [ ] pack");
        assert_eq!(run("  - [ ] pa|ck", "^"), "  |- [ ] pack");
        assert_eq!(run("  - [ ] pa|ck", "<home>"), "  |- [ ] pack");
    }

    #[test]
    fn on_the_page_line_motions_count_columns_from_the_text_and_land_in_it() {
        // `j`/`k` keep the column after where each line's text starts; never in a marker or indentation.
        assert_eq!(run_on_page("|plain\n- item", "j"), "plain\n- |item");
        assert_eq!(run_on_page("pl|ain\n  - item", "j"), "plain\n  - it|em");
        assert_eq!(run_on_page("plain\n  - it|em", "k"), "pl|ain\n  - item");
        assert_eq!(run_on_page("- [ ] |a\n- [ ] b", "j"), "- [ ] a\n- [ ] |b");
        assert_eq!(run_on_page("> q|uote\n> more", "j"), "> quote\n> m|ore");
        // From inside a marker the column is the text's first.
        assert_eq!(run_on_page("-| a\n- bee", "j"), "- a\n- |bee");
        // An empty item's text starts at its end: the caret stands there, not on its space.
        assert_eq!(run_on_page("|x\n- ", "j"), "x\n- |");
        // `+`, `-`, `gg` and `G` go to where the text starts.
        assert_eq!(run_on_page("|x\n  - item", "+"), "x\n  - |item");
        assert_eq!(run_on_page("x\n  - it|em", "-"), "|x\n  - item");
        assert_eq!(run_on_page("|x\n- [ ] item", "G"), "x\n- [ ] |item");
        assert_eq!(run_on_page("## Head\nx|", "gg"), "## |Head\nx");
        // In source, Vim's own columns and first non-blanks.
        assert_eq!(run("|plain\n- item", "j"), "plain\n|- item");
        assert_eq!(run("|x\n  - item", "+"), "x\n  |- item");
    }

    #[test]
    fn tab_and_shift_tab_nest_list_items_in_normal_and_visual_mode() {
        let clip = || None;
        let cx = Ctx { text: "- a\n- b", selection: 4..4, clipboard: &clip, page_lines: 20, page_start: 0, page: None };
        let mut vim = Vim::new();
        assert_eq!(vim.key(&Key::named("tab"), &cx), Some(vec![Effect::Nest { out: false, count: 1 }]));
        assert_eq!(vim.key(&Key::named("shift-tab"), &cx), Some(vec![Effect::Nest { out: true, count: 1 }]));
        // A count repeats it, in one effect: the host keeps the selection through every repetition.
        vim.key(&Key::char('3'), &cx);
        assert_eq!(vim.key(&Key::named("tab"), &cx), Some(vec![Effect::Nest { out: false, count: 3 }]));
        assert_eq!(vim.mode(), Mode::Normal);
        // In Visual mode, over the selection; Visual mode ends.
        let mut vim = Vim::new();
        vim.key(&Key::char('V'), &cx);
        assert_eq!(vim.key(&Key::named("shift-tab"), &cx), Some(vec![Effect::Nest { out: true, count: 1 }]));
        assert_eq!(vim.mode(), Mode::Normal);
        // After an operator it's no motion: the operator is cancelled.
        let mut vim = Vim::new();
        vim.key(&Key::char('d'), &cx);
        assert_eq!(vim.key(&Key::named("tab"), &cx), Some(Vec::new()));
        assert_eq!(vim.status(), None);
    }
}
