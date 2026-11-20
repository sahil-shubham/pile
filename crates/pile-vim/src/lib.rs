//! Vim keys for the page, as a state machine with no GPUI in it: a key and the page's text go in,
//! effects come out (edits, caret moves, selections, the clipboard), and the pad applies them
//! through the editor, so every vim edit is an ordinary, undoable, logged change.
//!
//! What's here is the part of Vim people use for prose: Normal, Insert, Visual and Visual Line
//! modes; counts; motions (`h j k l w b e W B E 0 ^ $ gg G { } f F t T ; , % + - gj gk`, Ctrl-D/U);
//! the operators `d c y > <` with any motion or text object (`iw aw iW aW` quotes, brackets, `ip
//! ap`); `x X s S r D C Y p P J ~ u` Ctrl-R; `i a I A o O`; `.`; Tab and Shift-Tab on list items
//! (as the page's own Tab and Shift-Tab); search with `/ ? n N * #` (also after an operator,
//! `d/word`), its matches highlighted on the page as ⌘F's are (`incsearch` and `hlsearch` from
//! the writer's config, both on when it says nothing) until `:noh`; a
//! small command line (`:w`, `:q`, `:wq`, `:x`, `:N`, `:noh`, and `ZZ`); `gd` / `gD` to follow the link
//! under the caret here or in a new window; and Space as the leader (`Leader`). Yanks and deletes
//! go to the system clipboard (as `clipboard=unnamed`, so `"+` and `"*` are that clipboard), and
//! `p` pastes whatever is on it. Insert mode is left with Esc, Ctrl-[, and the key sequences the
//! writer's own Vim config maps to Esc (`config`: `inoremap jk <Esc>`), never with any of pile's
//! choosing. [`COMMANDS`] lists all of it, by kind, for Help → Keyboard Shortcuts; a test types
//! each one and checks it runs.
//!
//! A Vim command pile's Vim lacks (registers, marks, macros, Replace mode, `gU`, `:s`, … the
//! families in [`MISSING`] and [`MISSING_EX`]) is refused by name: an [`Effect::Notice`] says so,
//! the keys it takes (a register's name, a mark's, the motion after `gU`, the command after `"a`)
//! are swallowed with it, and nothing runs, where its letters used to run as other commands
//! (`"ayy` typed `yy` in Insert mode). `:q!` and `ZQ` are refused too, with why: pile keeps every
//! keystroke, so there is nothing unsaved to throw away, and closing the window would keep what
//! `:q!` promises to drop; `u` (or ⌘Z) takes changes back, `:q` closes.
//!
//! Positions are byte offsets into the text, always on character boundaries. In Normal mode the
//! caret sits on a character (never past the last one of a non-empty line). On the page a line's
//! block marker hides until the caret steps into it (`Ctx::page`): `0` goes to the marker's start,
//! `^` and `I` to where the line's text starts, `h` stops at the marker's start.
//!
//! `j` and `k`, and the arrows, go by the page's display rows, the lines as the page wraps them, in Normal and
//! charwise Visual mode, as LazyVim's `v:count == 0 ? 'gj' : 'j'` does: a paragraph written as one line is a few
//! rows, and `j` steps down one. With a count (`3j`) or an operator (`dj`, `>j`) they are lines, linewise, as are
//! Visual Line mode, `+`, `-`, `gg` and `G`. Rows are the host's to say ([`Ctx::rows`]); without them (a `.` being
//! replayed) `j` and `k` are lines. `gj` and `gk` are the same steps, counted in rows. Up from the page's first
//! row opens the frontmatter folded above it ([`Effect::OpenFrontmatter`]), as ↑ does.

pub mod config;

use std::ops::Range;
use std::time::Instant;

/// One keystroke, as Vim sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The key's name: `escape`, `enter`, `backspace`, `left`, …, or the character for printable
    /// keys.
    pub name: String,
    /// The character it types, if any.
    pub ch: Option<char>,
    pub ctrl: bool,
    /// When it was pressed, for the writer's Insert-mode escapes (`jk`) and how long their keys
    /// may wait for each other; `None` (a key built in a test) waits as long as it likes.
    pub at: Option<Instant>,
}

impl Key {
    pub fn char(c: char) -> Self {
        Key {
            name: c.to_string(),
            ch: Some(c),
            ctrl: false,
            at: None,
        }
    }

    pub fn named(name: &str) -> Self {
        Key {
            name: name.to_owned(),
            ch: None,
            ctrl: false,
            at: None,
        }
    }

    pub fn ctrl(c: char) -> Self {
        Key {
            name: c.to_string(),
            ch: None,
            ctrl: true,
            at: None,
        }
    }

    /// The key, pressed at `at`.
    pub fn at(mut self, at: Instant) -> Self {
        self.at = Some(at);
        self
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
    /// Open the frontmatter the page folds away above its first row, as ↑ from that row does (PLAN-editor D26):
    /// `k` there. The caret goes in it where [`RowTo::at`] said, in an [`Effect::Cursor`] after this.
    OpenFrontmatter,
    /// `:w`, `:q`.
    Save,
    Close,
    /// A leader key (Space, then a key): something for the window to open.
    Leader(Leader),
    /// `gd`: go to the link under the caret.
    FollowLink,
    /// `gD`: open the link under the caret in a new window.
    FollowLinkInNewWindow,
    /// Say this in the page's one-line notice: a command pile's Vim refuses, and why.
    Notice(String),
    /// `/` or `?` being typed, with `incsearch`: the matches of the pattern so far show, every one
    /// with `hlsearch` (`all`), else only the one the search would land on from `from` (after it,
    /// or before it backwards); that one is the current match and comes into view. The caret
    /// stays. An empty pattern shows none.
    SearchTyping {
        pattern: String,
        match_case: bool,
        from: usize,
        forward: bool,
        all: bool,
    },
    /// A search moved the caret (`/` or `?` and Enter, `n`, `N`, `*`, `#`, an operator over one) or
    /// found nothing: the match at the caret is the current one, the count shows, and with
    /// `hlsearch` (`all`) every match stays highlighted, through edits, until `:nohlsearch` or the
    /// next search.
    Searched {
        pattern: String,
        match_case: bool,
        all: bool,
    },
    /// The search's highlights go: `:nohlsearch`, or Esc (or Backspace past the `/`) while the
    /// pattern is typed, which also brings the view back to the caret (`back`).
    SearchCleared { back: bool },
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

/// A family of Vim commands pile's Vim lacks, refused by name (`Effect::Notice`) instead of
/// letting its letters run as other commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The keys that start it, as Vim's docs write them (`m`, `gU`, `Ctrl-V`).
    pub keys: &'static str,
    /// What it is, as the notice names it.
    pub what: &'static str,
    /// What it takes after its keys, swallowed with it.
    pub takes: Takes,
}

/// What a missing command takes after its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    /// One key, a name: a mark's (`ma`), a register's (`qa`), `zz`'s `z`.
    Name,
    /// A register's name, then the command it's for (`"ayy`); `"+` and `"*` are the clipboard,
    /// which every yank and put already uses, so they're taken and do nothing.
    Register,
    /// A motion or text object, as an operator does (`gUiw`).
    Motion,
}

const fn missing(keys: &'static str, what: &'static str, takes: Takes) -> Missing {
    Missing { keys, what, takes }
}

/// Normal and Visual mode commands pile's Vim lacks. `Ctrl-` keys are written as Vim's docs do;
/// an unknown `g`, `z`, `Z`, `[`, `]` or `Ctrl-W` command is refused by its keys alone.
pub const MISSING: &[Missing] = &[
    missing("\"", "registers", Takes::Register),
    missing("m", "marks", Takes::Name),
    missing("'", "marks", Takes::Name),
    missing("`", "marks", Takes::Name),
    missing("q", "macros", Takes::Name),
    missing("@", "macros", Takes::Name),
    missing("R", "Replace mode", Takes::Nothing),
    missing("U", "undoing a whole line", Takes::Nothing),
    missing("H", "screen-line motions", Takes::Nothing),
    missing("M", "screen-line motions", Takes::Nothing),
    missing("L", "screen-line motions", Takes::Nothing),
    missing("(", "sentence motions", Takes::Nothing),
    missing(")", "sentence motions", Takes::Nothing),
    missing("K", "looking up the word", Takes::Nothing),
    missing("Q", "Ex mode", Takes::Nothing),
    missing("&", "repeating :s", Takes::Nothing),
    missing("|", "the column motion", Takes::Nothing),
    missing("=", "reindenting", Takes::Motion),
    missing("!", "filtering through a command", Takes::Motion),
    missing("z", "scrolling and folds", Takes::Name),
    missing("[", "bracket motions", Takes::Name),
    missing("]", "bracket motions", Takes::Name),
    missing("gu", "case operators", Takes::Motion),
    missing("gU", "case operators", Takes::Motion),
    missing("g~", "case operators", Takes::Motion),
    missing("g?", "rot13", Takes::Motion),
    missing("gq", "formatting", Takes::Motion),
    missing("gw", "formatting", Takes::Motion),
    missing("gv", "reselecting", Takes::Nothing),
    missing("gi", "inserting where Insert mode last stopped", Takes::Nothing),
    missing("ge", "backward word ends", Takes::Nothing),
    missing("gE", "backward word ends", Takes::Nothing),
    missing("gJ", "joining without spaces", Takes::Nothing),
    missing("g;", "the change list", Takes::Nothing),
    missing("g,", "the change list", Takes::Nothing),
    missing("gn", "selecting matches", Takes::Nothing),
    missing("gN", "selecting matches", Takes::Nothing),
    missing("g*", "searching inside words", Takes::Nothing),
    missing("g#", "searching inside words", Takes::Nothing),
    missing("g&", "repeating :s", Takes::Nothing),
    missing("gf", "opening the file under the caret", Takes::Nothing),
    missing("gx", "opening the address under the caret", Takes::Nothing),
    missing("Ctrl-V", "Visual Block mode", Takes::Nothing),
    missing("Ctrl-A", "adding to numbers", Takes::Nothing),
    missing("Ctrl-X", "adding to numbers", Takes::Nothing),
    missing("Ctrl-O", "the jump list", Takes::Nothing),
    missing("Ctrl-I", "the jump list", Takes::Nothing),
    missing("Ctrl-F", "scrolling by pages", Takes::Nothing),
    missing("Ctrl-B", "scrolling by pages", Takes::Nothing),
    missing("Ctrl-E", "scrolling by lines", Takes::Nothing),
    missing("Ctrl-Y", "scrolling by lines", Takes::Nothing),
    missing("Ctrl-G", "file information", Takes::Nothing),
    missing("Ctrl-]", "tags", Takes::Nothing),
    missing("Ctrl-^", "the alternate file", Takes::Nothing),
    missing("Ctrl-W", "windows", Takes::Name),
    missing("is", "sentence objects", Takes::Nothing),
    missing("as", "sentence objects", Takes::Nothing),
    missing("it", "tag objects", Takes::Nothing),
    missing("at", "tag objects", Takes::Nothing),
];

/// Ex commands pile's Vim lacks: (the name, the shortest abbreviation Vim takes, what it is).
/// Any other command pile doesn't run is refused by its name alone.
pub const MISSING_EX: &[(&str, usize, &str)] = &[
    ("substitute", 1, "substitute"),
    ("&&", 1, "substitute"),
    ("~", 1, "substitute"),
    ("global", 1, "global commands"),
    ("vglobal", 1, "global commands"),
    ("!", 1, "shell commands"),
    ("read", 1, "reading files in"),
    ("edit", 1, "opening files by name"),
    ("enew", 3, "opening files by name"),
    ("split", 2, "split windows"),
    ("vsplit", 2, "split windows"),
    ("new", 3, "split windows"),
    ("vnew", 3, "split windows"),
    ("tabedit", 4, "tabs"),
    ("tabnew", 6, "tabs"),
    ("buffer", 1, "buffers"),
    ("bnext", 2, "buffers"),
    ("bprevious", 2, "buffers"),
    ("ls", 2, "buffers"),
    ("set", 2, "options"),
    ("setlocal", 4, "options"),
    ("help", 1, "help"),
    ("delete", 1, "line commands"),
    ("yank", 1, "line commands"),
    ("move", 1, "line commands"),
    ("copy", 2, "line commands"),
    ("t", 1, "line commands"),
    ("join", 1, "line commands"),
    ("normal", 4, "running Normal commands"),
    ("sort", 3, "sorting lines"),
    ("undo", 1, "the undo commands"),
    ("redo", 3, "the undo commands"),
    ("registers", 3, "registers"),
    ("display", 2, "registers"),
    ("marks", 5, "marks"),
    ("mark", 2, "marks"),
    ("k", 1, "marks"),
    ("map", 3, "mappings"),
    ("noremap", 2, "mappings"),
    ("nnoremap", 2, "mappings"),
    ("inoremap", 3, "mappings"),
    ("source", 2, "sourcing scripts"),
    ("qall", 2, "quitting every window"),
    ("quitall", 5, "quitting every window"),
    ("wqall", 3, "quitting every window"),
    ("xall", 2, "quitting every window"),
    ("cquit", 2, "quitting every window"),
];

/// A command pile's Vim runs, as Help → Keyboard Shortcuts lists it: its keys, each a way to
/// run it (`h`, `j`…), written as Vim's docs write them (`Ctrl-D`, `f{char}`, `/{text}`,
/// `:{line}`), and what it does. A test types every one and checks it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub keys: &'static [&'static str],
    pub what: &'static str,
}

/// Commands that go together, under a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commands {
    pub title: &'static str,
    pub commands: &'static [Command],
}

const fn cmd(keys: &'static [&'static str], what: &'static str) -> Command {
    Command { keys, what }
}

/// Everything pile's Vim does in Normal, Insert and Visual mode and on its command line, by kind
/// (the leader's keys are [`LEADER_KEYS`]; what it refuses, [`MISSING`] and [`MISSING_EX`]).
pub const COMMANDS: &[Commands] = &[
    Commands {
        title: "Moving",
        commands: &[
            cmd(&["h", "j", "k", "l"], "Left, down, up, right (down and up go by rows as a line wraps)"),
            cmd(&["w", "b", "e"], "Next word, back a word, the word's end"),
            cmd(&["W", "B", "E"], "The same, punctuation and all"),
            cmd(&["0", "^", "$"], "Line start, where its text starts, line end"),
            cmd(&["gg", "G"], "Page start, page end (after a count, that line)"),
            cmd(&["{", "}"], "Previous, next paragraph"),
            cmd(&["f{char}", "F{char}", "t{char}", "T{char}"], "To a character on the line, or next to it"),
            cmd(&[";", ","], "The last f or t again, or back"),
            cmd(&["%"], "The matching bracket"),
            cmd(&["+", "-"], "The next line's text, the previous line's"),
            cmd(&["gj", "gk"], "Down, up by rows, counted in rows (3j counts lines)"),
            cmd(&["Ctrl-D", "Ctrl-U"], "Half a page down, up"),
        ],
    },
    Commands {
        title: "Operators",
        commands: &[
            cmd(&["d", "c", "y"], "Delete, change, copy: then a motion or object (dw, ci\")"),
            cmd(&[">", "<"], "Nest, un-nest: then a motion or object"),
            cmd(&["dd", "cc", "yy", ">>", "<<"], "The same, on whole lines"),
            cmd(&["D", "C", "Y"], "Delete, change to the line's end; copy the line"),
        ],
    },
    Commands {
        title: "Text objects, after an operator or in Visual mode",
        commands: &[
            cmd(&["iw", "aw"], "A word, or with the space after it"),
            cmd(&["iW", "aW"], "The same, punctuation and all"),
            cmd(&["i\"", "a\"", "i'", "a'", "i`", "a`"], "Inside quotes, or with them"),
            cmd(&["i(", "a(", "ib", "ab"], "Inside ( ), or with them"),
            cmd(&["i[", "a["], "Inside [ ], or with them"),
            cmd(&["i{", "a{", "iB", "aB"], "Inside { }, or with them"),
            cmd(&["i<", "a<"], "Inside < >, or with them"),
            cmd(&["ip", "ap"], "A paragraph, or with the blank lines after it"),
        ],
    },
    Commands {
        title: "Editing",
        commands: &[
            cmd(&["x", "X"], "Delete the character, the one before it"),
            cmd(&["s", "S"], "Change the character, the line"),
            cmd(&["r{char}"], "Replace the character"),
            cmd(&["~"], "Switch the character's case"),
            cmd(&["J"], "Join the next line to this one"),
            cmd(&["p", "P"], "Paste after, before"),
            cmd(&["u", "Ctrl-R"], "Undo, redo"),
            cmd(&["."], "The last change again"),
            cmd(&["Tab", "Shift-Tab"], "Nest, un-nest a list item"),
        ],
    },
    Commands {
        title: "Insert mode",
        commands: &[
            cmd(&["i", "a"], "Before the caret, after it"),
            cmd(&["I", "A"], "Where the line's text starts, at its end"),
            cmd(&["o", "O"], "A new line below (the list goes on), above"),
            cmd(&["Esc", "Ctrl-["], "Back to Normal mode"),
        ],
    },
    Commands {
        title: "Visual mode",
        commands: &[
            cmd(&["v", "V"], "Select characters, whole lines"),
            cmd(&["o"], "To the selection's other end"),
            cmd(&["d", "c", "y", ">", "<"], "Delete, change, copy, nest, un-nest it"),
            cmd(&["~", "u", "U"], "Switch its case, lowercase, uppercase"),
            cmd(&["p"], "Replace it with what's copied"),
            cmd(&["J"], "Join its lines"),
            cmd(&["I", "A"], "Type before it, after it"),
        ],
    },
    Commands {
        title: "Search",
        commands: &[
            cmd(&["/{text}", "?{text}"], "Search forward, back (Return goes)"),
            cmd(&["n", "N"], "The next match, the one before"),
            cmd(&["*", "#"], "The word under the caret, forward, back"),
            cmd(&[":noh"], "Clear the highlighted matches"),
        ],
    },
    Commands {
        title: "Command line",
        commands: &[
            cmd(&[":w"], "Save (pile saves as you type, too)"),
            cmd(&[":q", ":wq", ":x", "ZZ"], "Save and close the window"),
            cmd(&[":{line}", ":$"], "To that line, the last line"),
            cmd(&["gd", "gD"], "Follow the link under the caret, in a new window"),
        ],
    },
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
    /// The page's own matcher (pile's find, `pile_markdown::search`), so `/bold text` finds what
    /// the page shows (`**bold** text`) and `n` walks the matches ⌘G does: given the pattern,
    /// whether case matters, an offset and the direction, the start of the next match after the
    /// offset (or the last before it), wrapping, never inside the folded frontmatter. `None`:
    /// Vim searches the bytes itself (text it edits on its own, a `.` being replayed).
    pub search: Option<PageSearch<'a>>,
    /// The page's display rows, as the host has laid them out: one step down or up from a place on the page, so
    /// `j` and `k` go by the lines as the page wraps them (module docs). `None`: nothing on a screen (text Vim
    /// edits on its own, a `.` being replayed), where they go by lines.
    pub rows: Option<Rows<'a>>,
}

/// The page's matcher a host gives Vim ([`Ctx::search`]): pattern, whether case matters, offset,
/// forward; what it found.
pub type PageSearch<'a> = &'a dyn Fn(&str, bool, usize, bool) -> Found;

/// The host's display rows ([`Ctx::rows`]): where one row down or up from a place on the page is.
pub type Rows<'a> = &'a dyn Fn(RowFrom) -> RowTo;

/// A step by one display row, asked of the host ([`Ctx::rows`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowFrom {
    /// The character the caret is on.
    pub at: usize,
    /// Down, else up.
    pub forward: bool,
    /// The x the steps before this one aimed at, in the host's own measure: where the caret keeps to as it
    /// passes short rows. `None` aims where the caret is.
    pub goal: Option<f32>,
    /// A Visual mode's head steps: it never opens the frontmatter.
    pub select: bool,
}

/// Where a step by one display row came to ([`RowFrom`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowTo {
    /// The character the caret lands on (past a row's end, that row's last one); [`RowFrom::at`] again where
    /// there is no row to go to.
    pub at: usize,
    /// The goal to give the next step.
    pub goal: Option<f32>,
    /// The step went up out of the page's first row: into the frontmatter the page folds away. The host opens it
    /// ([`Effect::OpenFrontmatter`]) and `at` is where the caret goes there.
    pub opens: bool,
}

/// What the page's matcher found ([`PageSearch`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// The start of the match.
    At(usize),
    /// No match.
    Nothing,
    /// The page's search text isn't made yet: the search waits for it ([`Vim::waiting`]) and runs
    /// when the host calls [`Vim::resume`], before any later key.
    NotYet,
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
    /// After the keys of a missing command that takes a name (`MISSING[n]`).
    Missing(usize),
    /// After `Z`.
    Z,
}

/// A key typed in Insert mode, for the writer's escapes (`jk`): what, when, and where the caret
/// went after it.
#[derive(Clone, Debug)]
struct Typed {
    c: char,
    at: Option<Instant>,
    caret: usize,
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

/// How far from the page's left edge a step by display rows aims after `$`: past every row, so the caret stays at
/// row ends (in the host's pixels).
const ROW_END: f32 = 1.0e6;

/// What `j` and `k` aim for, and the caret as they left it. An aim holds only while the caret is still there: a
/// click, an undo, the frontmatter opening or any other move not their own starts again from where the caret is.
#[derive(Clone, Copy, Debug, Default)]
struct Aim {
    /// Where the caret was left.
    at: Option<usize>,
    /// The column a step by lines aims for, in characters; `usize::MAX` after `$`.
    column: Option<usize>,
    /// The x a step by display rows aims for, in the host's measure ([`RowFrom::goal`]).
    x: Option<f32>,
}

#[derive(Clone)]
pub struct Vim {
    mode: Mode,
    /// Visual mode's ends: where it started and where the caret is.
    anchor: usize,
    head: usize,
    count: Option<usize>,
    op: Option<Op>,
    op_count: Option<usize>,
    wait: Wait,
    /// What `j` and `k` aim for.
    aim: Aim,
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
    /// Insert-mode key sequences that leave Insert mode, from the writer's own Vim config.
    escapes: Vec<config::Escape>,
    /// The keys typed in a row in Insert mode, as long as the longest escape needs.
    typed: Vec<Typed>,
    /// The command a refused one was for (`"a` then `yy`), played on a copy whose effects are
    /// dropped, until it ends.
    discard: Option<Box<Vim>>,
    /// `q` and a register were refused: the next `q` would have ended the recording.
    recording: bool,
    /// A search's matches stay highlighted after it (`hlsearch`, from the writer's config).
    hlsearch: bool,
    /// A search's matches highlight while its pattern is typed (`incsearch`).
    incsearch: bool,
    /// A search motion waiting for the page's search text ([`Found::NotYet`]), with its count and
    /// operator still pending: [`Vim::resume`] runs it.
    deferred: Option<Motion>,
    /// The page's matcher just answered [`Found::NotYet`].
    not_yet: bool,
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
            aim: Aim::default(),
            find: None,
            search: None,
            cmdline: None,
            register: None,
            keys: Vec::new(),
            last_change: None,
            insert: None,
            replaying: false,
            escapes: Vec::new(),
            typed: Vec::new(),
            discard: None,
            recording: false,
            hlsearch: config::HLSEARCH,
            incsearch: config::INCSEARCH,
            deferred: None,
            not_yet: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Takes the writer's config: the Insert-mode sequences that leave Insert mode, and
    /// `hlsearch` and `incsearch`.
    pub fn set_config(&mut self, config: &config::Config) {
        self.escapes = config.escapes.clone();
        self.typed.clear();
        self.hlsearch = config.hlsearch();
        self.incsearch = config.incsearch();
    }

    /// Back to Normal mode with nothing pending (a new document).
    pub fn reset_mode(&mut self) {
        self.mode = Mode::Normal;
        self.insert = None;
        self.cmdline = None;
        self.typed.clear();
        self.discard = None;
        self.recording = false;
        self.deferred = None;
        self.reset();
    }

    /// The pattern `n` and `N` look for, set from elsewhere: the find bar's query, so `n` after
    /// ⌘F walks the same matches (forward, as after `/`).
    pub fn set_search(&mut self, pattern: &str) {
        if !pattern.is_empty() {
            self.search = Some((pattern.to_owned(), true));
        }
    }

    /// The pattern `n` and `N` look for (what `/`, `?`, `*` or `#` last searched), and whether it
    /// searched forward.
    pub fn last_search(&self) -> Option<(&str, bool)> {
        self.search.as_ref().map(|(p, forward)| (p.as_str(), *forward))
    }

    /// A search motion is waiting for the page's search text ([`Found::NotYet`]). Before anything
    /// else reaches the page (the next key, ⌘G) the host makes the search text and calls
    /// [`Vim::resume`], so commands run in the order they were typed; a click elsewhere
    /// [`cancel`](Vim::cancel_waiting)s it, as a click ends Vim's pending operator.
    pub fn waiting(&self) -> bool {
        self.deferred.is_some()
    }

    /// The waiting search motion goes, with its count and operator (the caret was moved
    /// elsewhere first).
    pub fn cancel_waiting(&mut self) {
        if self.deferred.take().is_some() {
            self.reset();
        }
    }

    /// The page's search text is made: the search motion that waited for it runs, with its count
    /// and operator (`dn`, `d/word`), as if its key were pressed now.
    pub fn resume(&mut self, cx: &Ctx) -> Vec<Effect> {
        match self.deferred.take() {
            Some(motion) => self.motion(motion, cx),
            None => Vec::new(),
        }
    }

    /// What to show while keys are pending: the command line, a partial command, or the mode.
    pub fn status(&self) -> Option<String> {
        if let Some(probe) = &self.discard {
            return probe.status();
        }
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
    /// (typing in Insert mode, ⌘ shortcuts anywhere). A key while a search [`waiting`] gives it up,
    /// with its count and operator: the host [`resume`]s it first instead.
    ///
    /// [`waiting`]: Vim::waiting
    /// [`resume`]: Vim::resume
    pub fn key(&mut self, key: &Key, cx: &Ctx) -> Option<Vec<Effect>> {
        self.cancel_waiting();
        match self.mode {
            Mode::Insert if key.is_escape() => {
                self.typed.clear();
                Some(self.escape_insert(cx))
            }
            Mode::Insert => self.insert_key(key, cx),
            _ => Some(self.command(key, cx)),
        }
    }

    /// A key in Insert mode: the editor types it, unless it ends one of the writer's escapes
    /// (`jk`) typed in a row, each key within the escape's timeout of the one before. Then the keys
    /// before it, already typed, are taken back, and Insert mode ends.
    fn insert_key(&mut self, key: &Key, cx: &Ctx) -> Option<Vec<Effect>> {
        let Some(c) = key.ch.filter(|_| !key.ctrl && !self.escapes.is_empty()) else {
            self.typed.clear();
            return None;
        };
        let t = cx.text;
        let caret = cx.selection.start.min(t.len());
        // A run goes on only from where the last key left the caret, with nothing selected.
        if !cx.selection.is_empty() || self.typed.last().is_none_or(|last| last.caret != caret) {
            self.typed.clear();
        }
        let ended = self.escapes.iter().find(|escape| {
            let keys: Vec<char> = escape.keys.chars().collect();
            let Some((&last, before)) = keys.split_last() else { return false };
            if last != c || before.len() > self.typed.len() {
                return false;
            }
            let run = &self.typed[self.typed.len() - before.len()..];
            let in_time = |a: Option<Instant>, b: Option<Instant>| match (escape.timeout, a, b) {
                (Some(timeout), Some(a), Some(b)) => b.saturating_duration_since(a) <= timeout,
                _ => true,
            };
            let start = run.first().map_or(caret, |r| r.caret - r.c.len_utf8());
            run.iter().map(|r| r.c).eq(before.iter().copied())
                && run.windows(2).all(|w| in_time(w[0].at, w[1].at))
                && run.last().is_none_or(|r| in_time(r.at, key.at))
                && t.get(start..caret).is_some_and(|s| s.chars().eq(before.iter().copied()))
        });
        if let Some(escape) = ended {
            let start = caret + c.len_utf8() - escape.keys.len();
            self.typed.clear();
            let without = splice(t, start..caret, "");
            let mut effects = vec![Effect::Edit {
                range: start..caret,
                text: String::new(),
            }];
            effects.extend(self.leave_insert(&without, start));
            return Some(effects);
        }
        let longest = self.escapes.iter().map(|e| e.keys.chars().count()).max().unwrap_or(1);
        self.typed.push(Typed {
            c,
            at: key.at,
            caret: cx.selection.start.min(t.len()) + c.len_utf8(),
        });
        let keep = longest.saturating_sub(1);
        if self.typed.len() > keep {
            self.typed.drain(..self.typed.len() - keep);
        }
        None
    }

    /// Leaves Insert mode: the caret steps back onto the last character typed, and what was
    /// typed is kept for `.`.
    fn escape_insert(&mut self, cx: &Ctx) -> Vec<Effect> {
        self.leave_insert(cx.text, cx.selection.start)
    }

    /// Leaves Insert mode in `t` with the caret at `caret`.
    fn leave_insert(&mut self, t: &str, caret: usize) -> Vec<Effect> {
        let caret = caret.min(t.len());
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
        self.aim = Aim::default();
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
        // The command a refused one was for runs on a copy, and nothing it does happens.
        if let Some(probe) = self.discard.as_mut() {
            probe.command(key, cx);
            if probe.idle() {
                self.discard = None;
            }
            return Vec::new();
        }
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
                    Some(c) => self.refuse(&format!("g{c}")),
                    None => self.cancel(),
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
                let i = if inner { 'i' } else { 'a' };
                return match key.ch {
                    Some(c @ ('p' | 'w' | 'W' | '"' | '\'' | '`' | '(' | ')' | 'b' | '[' | ']' | '{' | '}' | 'B' | '<' | '>')) => {
                        self.object(c, inner, cx)
                    }
                    Some(c) => self.refuse(&format!("{i}{c}")),
                    None => self.cancel(),
                };
            }
            Wait::Missing(n) => {
                let missing = MISSING[n];
                if key.is_escape() {
                    return self.cancel();
                }
                // `"+` and `"*` are the clipboard every yank and put uses: the command goes on.
                if missing.takes == Takes::Register && matches!(key.ch, Some('+' | '*')) {
                    return Vec::new();
                }
                let name = key.ch.map_or_else(|| format!("<{}>", key.name), String::from);
                let notice = notice(&format!("{}{name}", missing.keys), Some(missing.what));
                self.reset();
                match missing.takes {
                    Takes::Register => self.discard_next(None),
                    _ if missing.keys == "q" => self.recording = true,
                    _ => {}
                }
                return vec![notice];
            }
            Wait::Z => {
                return match key.ch {
                    Some('Z') => {
                        self.finish(false);
                        vec![Effect::Save, Effect::Close]
                    }
                    Some('Q') => {
                        self.reset();
                        vec![Effect::Notice(KEEPS_EVERYTHING.replace(":q!", "ZQ"))]
                    }
                    Some(c) => self.refuse(&format!("Z{c}")),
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
                "v" | "a" | "x" | "o" | "i" | "f" | "b" | "e" | "y" | "g" | "]" | "w" => {
                    self.refuse(&format!("Ctrl-{}", key.name.to_uppercase()))
                }
                "^" | "6" => self.refuse("Ctrl-^"),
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
        // `q` again after a refused `qa`: the end of a recording that never began.
        if c == 'q' && self.recording && self.op.is_none() && !self.visual() {
            self.recording = false;
            self.reset();
            return vec![notice("q", Some("macros"))];
        }
        // Visual mode's U uppercases, which pile has.
        if let Some(missing) = MISSING.iter().find(|m| m.keys.len() == c.len_utf8() && m.keys.starts_with(c))
            && !(c == 'U' && self.visual())
        {
            return self.refuse(missing.keys);
        }
        if c == 'Z' && self.op.is_none() && !self.visual() {
            self.wait = Wait::Z;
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

        // `/` and `?` move Visual mode's caret; `:` takes the selection's lines as its range, as
        // Vim does.
        if self.visual() && matches!(c, '/' | '?' | ':') {
            self.reset();
            if c == ':' {
                self.mode = Mode::Normal;
                self.cmdline = Some((':', "'<,'>".to_owned()));
                return vec![Effect::Cursor(clamp_normal(t, self.head))];
            }
            self.cmdline = Some((c, String::new()));
            return Vec::new();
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
            // `d/word<Enter>`, `c?the<Enter>`: the operator over the search, its keys kept for `.`.
            if matches!(c, '/' | '?') {
                self.cmdline = Some((c, String::new()));
                return Vec::new();
            }
            return self.cancel();
        }
        self.normal_command(c, cx)
    }

    fn cancel(&mut self) -> Vec<Effect> {
        self.reset();
        Vec::new()
    }

    /// Whether nothing is pending: a command has ended.
    fn idle(&self) -> bool {
        self.keys.is_empty()
            && self.cmdline.is_none()
            && self.wait == Wait::None
            && self.op.is_none()
            && self.count.is_none()
            && self.discard.is_none()
            && self.deferred.is_none()
    }

    /// Refuses the missing command `keys`, by its family's name when [`MISSING`] has it, else by
    /// its keys. What it takes after its keys is swallowed with it: a name (the notice waits for
    /// it), or a motion (played on a copy whose effects are dropped).
    fn refuse(&mut self, keys: &str) -> Vec<Effect> {
        let Some(n) = MISSING.iter().position(|m| m.keys == keys) else {
            self.reset();
            return vec![notice(keys, None)];
        };
        let missing = MISSING[n];
        let motion = missing.takes == Takes::Motion && self.op.is_none() && !self.visual();
        if matches!(missing.takes, Takes::Name | Takes::Register) {
            // The keys so far stay pending (the title bar shows `"`), waiting for the name.
            self.wait = Wait::Missing(n);
            return Vec::new();
        }
        self.reset();
        if motion {
            self.discard_next(Some(Op::Yank));
        }
        vec![notice(keys, Some(missing.what))]
    }

    /// Plays the next command on a copy and drops what it does: the command a refused register
    /// was for, or the motion after a refused operator (`op`, an operator with no effect on the
    /// text, so the copy takes a motion or text object as the real one would).
    fn discard_next(&mut self, op: Option<Op>) {
        let mut probe = self.clone();
        probe.reset();
        probe.discard = None;
        probe.replaying = true;
        probe.op = op;
        self.discard = Some(Box::new(probe));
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
        // Only the Esc itself typed: nothing pending for it to cancel.
        let idle = self.keys.len() <= 1 && self.count.is_none() && self.op.is_none();
        self.reset();
        if self.visual() {
            self.mode = Mode::Normal;
            return vec![Effect::Cursor(clamp_normal(cx.text, self.head))];
        }
        // A bare Esc in Normal mode clears the search's highlights as `:nohlsearch` does; the
        // pattern stays, so `n` and `N` bring them back.
        if idle && !self.replaying { vec![Effect::SearchCleared { back: false }] } else { Vec::new() }
    }

    // ---- motions ------------------------------------------------------------------------

    fn motion(&mut self, motion: Motion, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let from = self.cursor(cx);
        let pending = (self.count, self.op, self.op_count);
        let (n, typed) = self.take_count();
        let op = self.op.take();
        // `j`, `k` and the arrows go by display rows, the lines as the page wraps them, and so do `gj` and `gk`
        // (counted in rows): the host's step (`Ctx::rows`), in Normal and Visual mode. With a count (`3j`) or an
        // operator (`dj`) `j` and `k` are lines, linewise, as LazyVim's `v:count == 0 ? 'gj' : 'j'` has them; Visual
        // Line mode selects lines; an operator takes `gj` for `j`.
        let by_rows = match motion {
            Motion::RowDown | Motion::RowUp => true,
            Motion::Down | Motion::Up => !typed,
            _ => false,
        };
        if let Some(rows) = cx.rows.filter(|_| by_rows && op.is_none() && self.mode != Mode::VisualLine) {
            return self.by_rows(matches!(motion, Motion::Down | Motion::RowDown), n, rows, cx);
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
            if std::mem::take(&mut self.not_yet) {
                // The page's search text isn't made: the motion waits for it, its count and
                // operator with it.
                (self.count, self.op, self.op_count) = pending;
                self.deferred = Some(motion);
                return Vec::new();
            }
            self.cancel();
            return self.searched(motion).into_iter().collect();
        };
        let vertical = matches!(
            motion,
            Motion::Down
                | Motion::Up
                | Motion::HalfDown
                | Motion::HalfUp
                | Motion::RowDown
                | Motion::RowUp
                | Motion::LineEnd
        );
        if !vertical {
            self.aim = Aim::default();
        }
        let mut effects = match op {
            Some(op) => self.apply(op, from, to, kind, cx),
            None if self.visual() => {
                self.head = to.min(t.len());
                if vertical {
                    self.aim.at = Some(self.head);
                }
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
                if vertical {
                    self.aim.at = Some(at);
                }
                vec![Effect::Cursor(at)]
            }
        };
        effects.extend(self.searched(motion));
        effects
    }

    /// `n` display rows down or up from the caret, as the host has laid the page out ([`Ctx::rows`]); the caret lands
    /// on a character, as it must in Normal mode, and a Visual mode's head moves. The x the host aims at comes with
    /// the step to the next while the caret stays where this left it (`Aim`); after `$` it aims at every row's end.
    /// Up out of the page's first row the frontmatter opens, as ↑ does.
    fn by_rows(&mut self, forward: bool, n: usize, rows: Rows, cx: &Ctx) -> Vec<Effect> {
        let t = cx.text;
        let visual = self.visual();
        let from = self.cursor(cx);
        if self.aim.at != Some(from) {
            self.aim = Aim::default();
        }
        let end = self.aim.column == Some(usize::MAX);
        let mut goal = if end { Some(ROW_END) } else { self.aim.x };
        let (mut at, mut opens) = (from, false);
        for _ in 0..n {
            let to = rows(RowFrom { at, forward, goal, select: visual });
            goal = to.goal.or(goal);
            // In the text of its line, never in a marker it would show.
            let landed = if cx.page.is_some() { clamp_normal(t, to.at).max(text_start(cx, to.at)) } else { clamp_normal(t, to.at) };
            let moved = landed != at;
            at = landed;
            opens = to.opens;
            if opens || !moved {
                break;
            }
        }
        self.finish(false);
        self.aim = Aim { at: Some(at), column: end.then_some(usize::MAX), x: goal };
        if opens {
            return vec![Effect::OpenFrontmatter, Effect::Cursor(at)];
        }
        if visual {
            self.head = at;
            return vec![self.selection(t)];
        }
        if at == from {
            return Vec::new();
        }
        vec![Effect::Cursor(at)]
    }

    /// After a search motion, found or not: what the page shows of the search
    /// ([`Effect::Searched`]). Nothing for any other motion, or a `.` being replayed.
    fn searched(&self, motion: Motion) -> Option<Effect> {
        let (pattern, _) = self.search.as_ref().filter(|_| matches!(motion, Motion::SearchNext { .. }) && !self.replaying)?;
        Some(Effect::Searched { pattern: pattern.clone(), match_case: smartcase(pattern), all: self.hlsearch })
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
                // Up stops at the page's first line: the frontmatter folded above it isn't the page's (`k` from
                // the first row opens it, by rows).
                let first = line_of(t, cx.page_start.min(t.len())).min(line);
                let target = if down {
                    (line + step).min(last)
                } else {
                    line.saturating_sub(step).max(first)
                };
                if target == line {
                    return None;
                }
                // The aim holds while the caret is where the last `j`, `k` or `$` left it.
                if self.aim.at != Some(from) {
                    self.aim = Aim::default();
                }
                // On the page, columns count from where each line's text starts: a line's hidden
                // indentation and its marker are no columns, so `j` never lands in them.
                let goal = *self.aim.column.get_or_insert_with(|| page_column(cx, from));
                (to_page_column(cx, line_start_at(t, target), goal), Kind::Linewise)
            }
            Motion::LineStart => (first_stop(cx, from), Kind::Exclusive),
            Motion::FirstNonBlank => (text_start(cx, from), Kind::Exclusive),
            Motion::LineEnd => {
                self.aim = Aim { column: Some(usize::MAX), ..Aim::default() };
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
                let forward = forward != reverse;
                let match_case = smartcase(&pattern);
                let mut i = from;
                for _ in 0..n {
                    i = match cx.search {
                        Some(find) => match find(&pattern, match_case, i, forward) {
                            Found::At(at) => at,
                            Found::Nothing => return None,
                            Found::NotYet => {
                                self.not_yet = true;
                                return None;
                            }
                        },
                        None => search(t, &pattern, i, forward, cx.page_start)?,
                    };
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
        self.aim = Aim::default();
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
                        search: None,
                        rows: None,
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
                        search: None,
                        rows: None,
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
        // An operator's search (`d/word`) is part of its command, for `.`.
        if self.op.is_some() {
            self.keys.push(key.clone());
        }
        let search = matches!(kind, '/' | '?');
        // Esc, or Backspace past the `/`: the command line goes, with its operator, and a search's
        // highlights with it, the view back on the caret.
        let leave = |vim: &mut Vim| {
            vim.reset();
            if search && vim.incsearch && !vim.replaying { vec![Effect::SearchCleared { back: true }] } else { Vec::new() }
        };
        if key.is_escape() {
            return leave(self);
        }
        match key.name.as_str() {
            "backspace" => {
                if text.pop().is_none() {
                    return leave(self);
                }
            }
            "enter" => {}
            _ => {
                if let Some(c) = key.ch
                    && !key.ctrl
                {
                    text.push(c);
                }
            }
        }
        if key.name != "enter" {
            let typing = (search && self.incsearch && !self.replaying).then(|| Effect::SearchTyping {
                match_case: smartcase(&text),
                pattern: text.clone(),
                from: self.cursor(cx),
                forward: kind == '/',
                all: self.hlsearch,
            });
            self.cmdline = Some((kind, text));
            return typing.into_iter().collect();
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
            _ => self.ex(&text, cx),
        }
    }

    /// An Ex command line: `:w`, `:q`, `:wq`, `:x` (with or without `!`), `:wa`, `:up`, `:N`, `:$`
    /// and `:noh`. `:q!` is refused with why ([`KEEPS_EVERYTHING`]); anything else is refused by
    /// name.
    fn ex(&mut self, line: &str, cx: &Ctx) -> Vec<Effect> {
        let line = line.trim().trim_start_matches(':').trim_start();
        if line.is_empty() {
            return Vec::new();
        }
        // The range: line numbers, `.`, `$`, `%`, marks, and what joins them.
        let mut range_len = 0;
        let mut chars = line.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '0'..='9' | '.' | '$' | '%' | ',' | ';' | '+' | '-' | ' ' => range_len = i + 1,
                '\'' => range_len = chars.next().map_or(line.len(), |(i, c)| i + c.len_utf8()),
                _ => break,
            }
        }
        let (range, rest) = line.split_at(range_len);
        let range = range.trim();
        let name_len = match rest.find(|c: char| !c.is_ascii_alphabetic()) {
            Some(0) if rest.starts_with("&&") => 2,
            Some(0) => rest.chars().next().map_or(0, char::len_utf8),
            Some(n) => n,
            None => rest.len(),
        };
        let (name, after) = rest.split_at(name_len);
        let bang = name != "!" && after.starts_with('!');
        let args = after.strip_prefix('!').filter(|_| bang).unwrap_or(after).trim();
        let shown: String = line.chars().take(40).collect();
        let refuse = |what: Option<&str>| vec![notice(&format!(":{shown}"), what)];
        if name.is_empty() {
            // A line: `:12`, `:$`.
            if range == "$" {
                return self.motion(Motion::FileEnd, cx);
            }
            return match range.parse::<usize>() {
                Ok(n) => {
                    self.count = Some(n.max(1));
                    self.motion(Motion::FileEnd, cx)
                }
                Err(_) => refuse(Some("ranges")),
            };
        }
        let is = |full: &str, min: usize| abbrev(name, full, min);
        let file = !args.is_empty() || !range.is_empty();
        if is("write", 1) || name == "wq" || is("xit", 1) || is("exit", 3) {
            if file {
                return refuse(Some("writing to another file"));
            }
            return if is("write", 1) { vec![Effect::Save] } else { vec![Effect::Save, Effect::Close] };
        }
        if (is("update", 2) || is("wall", 2)) && !file {
            return vec![Effect::Save];
        }
        if (is("quit", 1) || is("close", 3)) && range.is_empty() {
            if bang {
                return vec![Effect::Notice(KEEPS_EVERYTHING.to_owned())];
            }
            return vec![Effect::Save, Effect::Close];
        }
        // The highlights go until the next search, `n` or `N` (Vim's `:nohlsearch`).
        if is("nohlsearch", 3) && range.is_empty() && args.is_empty() {
            return if self.replaying { Vec::new() } else { vec![Effect::SearchCleared { back: false }] };
        }
        let what = MISSING_EX.iter().find(|(full, min, _)| is(full, *min)).map(|(_, _, what)| *what);
        refuse(what)
    }
}

/// Why `:q!` and `ZQ` are refused.
pub const KEEPS_EVERYTHING: &str = "pile keeps every keystroke, so :q! has nothing to throw away: u takes changes back, :q closes";

/// The notice refusing a missing command.
fn notice(keys: &str, what: Option<&str>) -> Effect {
    Effect::Notice(match what {
        Some(what) => format!("pile's Vim doesn't have {what} ({keys}) yet"),
        None => format!("pile's Vim doesn't have {keys} yet"),
    })
}

/// Whether `word` is the Ex command `full`, or an abbreviation of it at least `min` long.
fn abbrev(word: &str, full: &str, min: usize) -> bool {
    word.len() >= min && full.starts_with(word)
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

/// Smartcase: case matters once the pattern has a capital.
fn smartcase(pattern: &str) -> bool {
    pattern.chars().any(char::is_uppercase)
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
        /// When the next key is pressed (`timed`), each 100 ms after the one before; `None`: keys
        /// without a time.
        clock: Option<Instant>,
        /// What Vim asked of the window: notices, saving, closing.
        said: Vec<Effect>,
        /// Every effect, in order.
        all: Vec<Effect>,
        /// The page's display rows (`Ctx::rows`): every line wraps each this many characters. `None`: no rows.
        rows: Option<usize>,
        /// Where the page starts and where its folded frontmatter opens (`Ctx::page_start`); `None`: nothing folded.
        folded: Option<(usize, usize)>,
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
                clock: None,
                said: Vec::new(),
                all: Vec::new(),
                rows: None,
                folded: None,
            }
        }

        /// With the writer's Vim config (Vimscript).
        fn vimrc(mut self, vimrc: &str) -> Self {
            self.vim.set_config(&config::Config::parse(config::Syntax::Vimscript, vimrc, std::path::Path::new("/vimrc")));
            self
        }

        /// With display rows `width` characters wide.
        fn wrapped(mut self, width: usize) -> Self {
            self.rows = Some(width);
            self
        }

        /// With the frontmatter folded away above the page, which starts at `page_start`; `k` from its first row opens
        /// it with the caret at `opens`.
        fn folded(mut self, page_start: usize, opens: usize) -> Self {
            self.folded = Some((page_start, opens));
            self
        }

        /// Keys pressed with times, 100 ms apart.
        fn timed(mut self) -> Self {
            self.clock = Some(Instant::now());
            self
        }

        /// A pause before the next key.
        fn wait(&mut self, ms: u64) -> &mut Self {
            if let Some(clock) = &mut self.clock {
                *clock += std::time::Duration::from_millis(ms);
            }
            self
        }

        fn keys(&mut self, keys: &str) -> &mut Self {
            for key in parse(keys) {
                let key = match self.clock {
                    Some(at) => {
                        self.clock = Some(at + std::time::Duration::from_millis(100));
                        key.at(at)
                    }
                    None => key,
                };
                let clip = self.clipboard.borrow().clone();
                let read = move || clip.clone();
                let effects = {
                    let text = &self.text;
                    let page = self.page.map(|f| move |at: usize| f(text, at));
                    let (width, folded) = (self.rows, self.folded);
                    let rows = width.map(|width| move |from: RowFrom| step_rows(text, width, folded, from));
                    let cx = Ctx {
                        text,
                        selection: self.selection.clone(),
                        clipboard: &read,
                        page_lines: 20,
                        page_start: folded.map_or(0, |(start, _)| start),
                        page: page.as_ref().map(|p| p as &dyn Fn(usize) -> (usize, usize)),
                        search: None,
                        rows: rows.as_ref().map(|r| r as Rows),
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
                        self.all.extend(effects.iter().cloned());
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
                                Effect::Notice(_) | Effect::Save | Effect::Close => self.said.push(effect.clone()),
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

    /// The display rows of a page whose lines wrap every `width` characters (`Ctx::rows`): one row down or up from
    /// `from`, aiming `goal` columns across the row as the editor's ↓ and ↑ do; past a row's end, its last character
    /// (the line's end on its last row, the document's end below the last). `folded` is the page's start and where
    /// up out of its first row opens the frontmatter.
    fn step_rows(text: &str, width: usize, folded: Option<(usize, usize)>, from: RowFrom) -> RowTo {
        let page_start = folded.map_or(0, |(start, _)| start);
        let (ls, le) = (line_start(text, from.at), line_end(text, from.at));
        let col = text[ls..from.at].chars().count();
        let x = from.goal.unwrap_or((col % width) as f32);
        let rows_in = |line: &str| line.chars().count().max(1).div_ceil(width);
        let (line, row) = if from.forward {
            if col / width + 1 < rows_in(&text[ls..le]) {
                (ls, col / width + 1)
            } else if le < text.len() {
                (le + 1, 0)
            } else {
                return RowTo { at: text.len(), goal: Some(x), opens: false };
            }
        } else if col / width > 0 {
            (ls, col / width - 1)
        } else if ls > page_start {
            let above = line_start(text, ls - 1);
            (above, rows_in(&text[above..ls - 1]) - 1)
        } else {
            return match folded {
                Some((_, opens)) if !from.select => RowTo { at: opens, goal: Some(x), opens: true },
                _ => RowTo { at: ls, goal: Some(x), opens: false },
            };
        };
        let end = line_end(text, line);
        let last = row + 1 == rows_in(&text[line..end]);
        let want = row * width + x as usize;
        let col = if last { want.min(text[line..end].chars().count()) } else { want.min((row + 1) * width - 1) };
        let at = text[line..end].char_indices().nth(col).map_or(end, |(i, _)| line + i);
        RowTo { at, goal: Some(x), opens: false }
    }

    /// `j` and `k` go by the page's display rows when the host has them (`Ctx::rows`), the lines as it wraps them:
    /// a count or an operator makes them lines, and `gj` and `gk` are rows whatever comes before them (Sahil,
    /// 2026-11-20: a paragraph is one line, and `j` crossed all of it).
    #[test]
    fn j_and_k_go_by_display_rows_and_a_count_or_an_operator_by_lines() {
        // Rows of five: `abcde|fghij|klmno`, then `pqrst|uvwxy`, then `z`.
        let rows = |marked: &str, keys: &str| Page::new(marked).wrapped(5).keys(keys).shown();
        let text = "a|bcdefghijklmno\npqrstuvwxy\nz";
        assert_eq!(rows(text, "j"), "abcdef|ghijklmno\npqrstuvwxy\nz");
        assert_eq!(rows(text, "jj"), "abcdefghijk|lmno\npqrstuvwxy\nz", "the line's third row");
        assert_eq!(rows(text, "jjj"), "abcdefghijklmno\np|qrstuvwxy\nz", "the next line's first row");
        assert_eq!(rows(text, "jjjj"), "abcdefghijklmno\npqrstu|vwxy\nz");
        assert_eq!(rows(text, "jjjjj"), "abcdefghijklmno\npqrstuvwxy\n|z", "a short line: its last character");
        assert_eq!(rows(text, "jjjjjk"), "abcdefghijklmno\npqrstu|vwxy\nz", "back up by the same rows");
        assert_eq!(rows("abcdefghijklmno\npqrstuv|wxy\nz", "kkk"), "abcdefg|hijklmno\npqrstuvwxy\nz");
        // The arrows are the same keys; `gj` and `gk` too.
        assert_eq!(rows(text, "<down><down>"), rows(text, "jj"));
        assert_eq!(rows("abcdefghijklmno\npqrstuv|wxy\nz", "<up>"), rows("abcdefghijklmno\npqrstuv|wxy\nz", "k"));
        assert_eq!(rows(text, "gjgj"), rows(text, "jj"));
        // With a count they are lines: `2j` two lines (the last, the column clamped), `2gj` two rows; a typed one too.
        assert_eq!(rows(text, "2j"), "abcdefghijklmno\npqrstuvwxy\n|z");
        assert_eq!(rows(text, "2gj"), "abcdefghijk|lmno\npqrstuvwxy\nz");
        assert_eq!(rows(text, "1j"), "abcdefghijklmno\np|qrstuvwxy\nz");
        assert_eq!(rows("abcdefghijklmno\npqrstuvwxy\n|z", "2k"), "|abcdefghijklmno\npqrstuvwxy\nz", "column 0");
        // An operator is linewise, by lines: `dj` takes two lines, whatever the rows (`dgj` too).
        assert_eq!(rows(text, "dj"), "|z");
        assert_eq!(rows(text, "dgj"), "|z");
        assert_eq!(rows("abcdefghijklmno\npqrstuvwxy\n|z", "dk"), "|abcdefghijklmno", "two lines, the line above and its own");
        // A host with no rows has lines only.
        assert_eq!(run(text, "j"), "abcdefghijklmno\np|qrstuvwxy\nz");
    }

    #[test]
    fn visual_mode_goes_by_rows_and_visual_line_mode_by_lines() {
        let rows = |marked: &str, keys: &str| Page::new(marked).wrapped(5).keys(keys).shown();
        let text = "a|bcdefghijklmno\npqrstuvwxy\nz";
        assert_eq!(rows(text, "vj"), "a[bcdefg]hijklmno\npqrstuvwxy\nz");
        assert_eq!(rows(text, "vjj"), "a[bcdefghijkl]mno\npqrstuvwxy\nz");
        assert_eq!(rows(text, "vjjk"), "a[bcdefg]hijklmno\npqrstuvwxy\nz");
        assert_eq!(rows(text, "Vj"), "[abcdefghijklmno\npqrstuvwxy]\nz");
        // A count is lines in Visual mode too.
        assert_eq!(rows(text, "v2j"), "a[bcdefghijklmno\npqrstuvwxy\nz]");
    }

    /// The x a step by rows aims at stays through short lines and rows, and goes when the caret is moved by anything
    /// that isn't a `j`, `k` or `$`: a click, an undo, the frontmatter opening. After `$` it is every row's end.
    #[test]
    fn the_aim_holds_only_while_the_caret_is_where_it_left_it() {
        let mut page = Page::new("abc|defgh\nij\nklmnopqrst").wrapped(5);
        page.keys("j");
        assert_eq!(page.shown(), "abcdefg|h\nij\nklmnopqrst", "the last row ends at `h`");
        page.keys("j");
        assert_eq!(page.shown(), "abcdefgh\ni|j\nklmnopqrst", "a two-character line: its last");
        page.keys("j");
        assert_eq!(page.shown(), "abcdefgh\nij\nklm|nopqrst", "the column it started with, back");
        // A click, then `j`: it aims where the click was, not where `j` had been aiming.
        let mut page = Page::new("abc|defgh\nij\nklmnopqrst").wrapped(5);
        page.keys("j");
        page.selection = 1..1;
        page.keys("j");
        assert_eq!(page.shown(), "abcdef|gh\nij\nklmnopqrst");
        // The same for lines: a click between `j` and `jj`.
        let mut page = Page::new("abc|def\nx\nabcdef");
        page.keys("3j");
        page.selection = 1..1;
        page.keys("2j");
        assert_eq!(page.shown(), "abcdef\nx\na|bcdef");
        // After `$` the caret stays at the ends of the rows, by rows or by lines.
        let rows = |marked: &str, keys: &str| Page::new(marked).wrapped(5).keys(keys).shown();
        assert_eq!(rows("ab|cdefghijklmno\npqrstuvwxy", "$j"), "abcdefghijklmno\npqrs|tuvwxy");
        assert_eq!(rows("ab|cdefghijklmno\npqrstuvwxy", "$jj"), "abcdefghijklmno\npqrstuvwx|y");
        assert_eq!(rows("ab|cdefghijklmno\npqrstuvwxy", "$jjk"), "abcdefghijklmno\npqrs|tuvwxy");
    }

    /// `j` on the last row goes to the end, on the last character; it isn't a dead key while rows are below.
    #[test]
    fn j_on_the_last_row_goes_to_the_end_and_k_comes_back_to_where_it_aimed() {
        let rows = |marked: &str, keys: &str| Page::new(marked).wrapped(5).keys(keys).shown();
        assert_eq!(rows("a|bcdefghij", "j"), "abcdef|ghij", "a row below: it moves");
        assert_eq!(rows("a|bcdefghij", "jj"), "abcdefghi|j", "the last row: the end");
        assert_eq!(rows("a|bcdefghij", "jjj"), "abcdefghi|j", "at the end: nowhere to go");
        assert_eq!(rows("a|bcdefghij", "jjjk"), "a|bcdefghij", "the x it aimed at before the end");
        assert_eq!(rows("abcdefgh|ij", "j"), "abcdefghi|j");
    }

    /// `k` from the page's first row opens the frontmatter folded above it, as ↑ does; the page's first line is where
    /// `gg` goes, and a line step never goes above it.
    #[test]
    fn gg_goes_to_the_page_start_and_k_there_opens_the_frontmatter() {
        let text = "---\nid: one\n---\n\nabcdefghij\nxy";
        let (start, opens) = (text.find("abc").unwrap(), text.find("\n---\n").unwrap());
        let on = |at: usize| format!("{}|{}", &text[..at], &text[at..]);
        let page = |at: usize| Page::new(&on(at)).wrapped(5).folded(start, opens);
        let mut p = page(text.len() - 1);
        p.keys("gg");
        assert_eq!(p.selection, start..start, "the page's first line, not the frontmatter's");
        // The first row: the frontmatter opens, the caret on the last character of its last property line.
        let mut p = page(start + 1);
        p.keys("k");
        assert_eq!(p.all, [Effect::OpenFrontmatter, Effect::Cursor(opens - 1)]);
        // The second row: the first, not the frontmatter.
        let mut p = page(start + 6);
        p.keys("k");
        assert_eq!(p.all, [Effect::Cursor(start + 1)]);
        p.keys("<up>");
        assert_eq!(p.all.last(), Some(&Effect::Cursor(opens - 1)), "↑ is the same key");
        // `gk` and `kk` from the second row.
        let mut p = page(start + 6);
        p.keys("kk");
        assert_eq!(p.all, [Effect::Cursor(start + 1), Effect::OpenFrontmatter, Effect::Cursor(opens - 1)]);
        // Lines never go above the page: a count, an operator, Visual Line mode do nothing there.
        for keys in ["3k", "dk", "Vk", "<c-u>"] {
            let mut p = page(start + 1);
            p.keys(keys);
            assert!(!p.all.iter().any(|e| matches!(e, Effect::Edit { .. } | Effect::OpenFrontmatter)), "{keys}: {:?}", p.all);
            assert_eq!(p.text, text, "{keys}");
        }
        // A Visual mode's head stops at the page's start: it never opens the frontmatter.
        let mut p = page(start + 1);
        p.keys("vk");
        assert!(!p.all.contains(&Effect::OpenFrontmatter));
        assert_eq!(p.selection, start..start + 2);
        // Without rows (nothing on a screen) `k` is a line step, and the first line has none above it.
        let mut p = Page::new(&on(start + 1)).folded(start, opens);
        p.keys("k");
        assert!(p.all.is_empty());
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
            search: None,
            rows: None,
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
            search: None,
            rows: None,
        };
        assert_eq!(
            page.vim.key(&Key::named("enter"), &cx),
            Some(vec![Effect::Save, Effect::Close])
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

    /// `/` and `n` go through the page's matcher when the host gives one: what it finds is
    /// where the caret goes, with smartcase deciding whether case matters (§3.8).
    #[test]
    fn search_uses_the_pages_matcher() {
        let text = "Some **bold** text, more bold text";
        let clip = || None;
        let asked = RefCell::new(Vec::new());
        // A page matcher that finds "bold text" through the markers, as pile's does.
        let starts = [7usize, 25];
        let find = |pattern: &str, case: bool, from: usize, forward: bool| {
            asked.borrow_mut().push((pattern.to_owned(), case));
            Found::At(if forward {
                starts.iter().copied().find(|&s| s > from).unwrap_or(starts[0])
            } else {
                starts.iter().copied().rev().find(|&s| s < from).unwrap_or(starts[1])
            })
        };
        let mut vim = Vim::new();
        let mut at = 0;
        let press = |vim: &mut Vim, key: Key, at: &mut usize| {
            let cx = Ctx {
                text,
                selection: *at..*at,
                clipboard: &clip,
                page_lines: 20,
                page_start: 0,
                page: None,
                search: Some(&find),
                rows: None,
            };
            for e in vim.key(&key, &cx).unwrap_or_default() {
                if let Effect::Cursor(c) = e {
                    *at = c;
                }
            }
        };
        for key in parse("/bold text") {
            press(&mut vim, key, &mut at);
        }
        press(&mut vim, Key::named("enter"), &mut at);
        assert_eq!(at, 7, "the bold word's text, past its markers");
        press(&mut vim, Key::char('n'), &mut at);
        assert_eq!(at, 25);
        press(&mut vim, Key::char('n'), &mut at);
        assert_eq!(at, 7, "wraps");
        press(&mut vim, Key::char('N'), &mut at);
        assert_eq!(at, 25);
        assert!(asked.borrow().iter().all(|(p, case)| p == "bold text" && !case), "smartcase: lower case ignores case");
        vim.set_search("Bold");
        press(&mut vim, Key::char('n'), &mut at);
        assert_eq!(asked.borrow().last(), Some(&("Bold".to_owned(), true)), "a capital makes case matter");
    }

    /// Keys on `text` with the caret at `at`, through the page's matcher `find`: every effect,
    /// the caret following `Cursor`.
    fn press_all(vim: &mut Vim, text: &str, at: &mut usize, keys: &str, find: PageSearch) -> Vec<Effect> {
        let clip = || None;
        let mut all = Vec::new();
        for key in parse(keys) {
            let cx = Ctx { text, selection: *at..*at, clipboard: &clip, page_lines: 20, page_start: 0, page: None, search: Some(find), rows: None };
            for e in vim.key(&key, &cx).unwrap_or_default() {
                if let Effect::Cursor(c) = e {
                    *at = c;
                }
                all.push(e);
            }
        }
        all
    }

    /// A matcher over `text`'s bytes, case-insensitive unless asked: as the page's, ready.
    fn bytes_matcher(text: &str) -> impl Fn(&str, bool, usize, bool) -> Found + '_ {
        move |pattern: &str, case: bool, from: usize, forward: bool| {
            let (hay, needle) = if case { (text.to_owned(), pattern.to_owned()) } else { (text.to_lowercase(), pattern.to_lowercase()) };
            let starts: Vec<usize> = hay.match_indices(&needle).map(|(i, _)| i).collect();
            let found = if forward {
                starts.iter().copied().find(|&s| s > from).or(starts.first().copied())
            } else {
                starts.iter().copied().rev().find(|&s| s < from).or(starts.last().copied())
            };
            found.map_or(Found::Nothing, Found::At)
        }
    }

    /// `incsearch`: each key typed after `/` shows the pattern so far from the caret, which stays;
    /// Enter moves it and keeps the matches (`hlsearch`), `n` and `N` too; Esc clears and brings
    /// the view back; Backspace past the `/` the same.
    #[test]
    fn typing_a_search_highlights_as_it_goes_and_enter_keeps_it() {
        let text = "one sun two Sun three sun";
        let find = bytes_matcher(text);
        let mut vim = Vim::new();
        let mut at = 0;
        let typing = |pattern: &str, from: usize, forward: bool| Effect::SearchTyping {
            pattern: pattern.into(),
            match_case: smartcase(pattern),
            from,
            forward,
            all: true,
        };
        assert_eq!(press_all(&mut vim, text, &mut at, "/su", &find), [typing("s", 0, true), typing("su", 0, true)]);
        assert_eq!(at, 0, "the caret stays while the pattern is typed");
        assert_eq!(press_all(&mut vim, text, &mut at, "<backspace>", &find), [typing("s", 0, true)]);
        let searched = |pattern: &str, all: bool| Effect::Searched { pattern: pattern.into(), match_case: smartcase(pattern), all };
        assert_eq!(press_all(&mut vim, text, &mut at, "un<enter>", &find)[2..], [Effect::Cursor(4), searched("sun", true)]);
        assert_eq!(press_all(&mut vim, text, &mut at, "n", &find), [Effect::Cursor(12), searched("sun", true)]);
        assert_eq!(press_all(&mut vim, text, &mut at, "N", &find), [Effect::Cursor(4), searched("sun", true)]);
        assert_eq!(press_all(&mut vim, text, &mut at, "?Su", &find)[1], typing("Su", 4, false), "a capital: case matters");
        assert_eq!(press_all(&mut vim, text, &mut at, "<esc>", &find), [Effect::SearchCleared { back: true }]);
        assert_eq!(at, 4, "Esc leaves the caret where it was");
        assert_eq!(vim.status(), None);
        assert_eq!(press_all(&mut vim, text, &mut at, "/x<backspace>", &find)[1], typing("", 4, true), "an empty pattern shows nothing");
        assert_eq!(press_all(&mut vim, text, &mut at, "<backspace>", &find), [Effect::SearchCleared { back: true }], "Backspace past the `/`");
        assert_eq!(vim.status(), None);
        // Nothing found: the count says so, the caret stays.
        assert_eq!(press_all(&mut vim, text, &mut at, "/moon<enter>", &find)[4..], [searched("moon", true)]);
        assert_eq!(at, 4);
    }

    /// `set nohlsearch`: the matches show only while the pattern is typed, and then only the one
    /// it would land on; `set noincsearch`: nothing shows while it's typed.
    #[test]
    fn hlsearch_and_incsearch_follow_the_writers_config() {
        let text = "one sun two sun";
        let find = bytes_matcher(text);
        let config = |vimrc: &str| config::Config::parse(config::Syntax::Vimscript, vimrc, std::path::Path::new("/vimrc"));
        let mut vim = Vim::new();
        vim.set_config(&config("set nohlsearch"));
        let mut at = 0;
        let effects = press_all(&mut vim, text, &mut at, "/sun<enter>", &find);
        assert!(matches!(effects[0], Effect::SearchTyping { all: false, .. }), "{effects:?}");
        assert_eq!(effects.last(), Some(&Effect::Searched { pattern: "sun".into(), match_case: false, all: false }));
        let mut vim = Vim::new();
        vim.set_config(&config("set noincsearch"));
        let mut at = 0;
        let effects = press_all(&mut vim, text, &mut at, "/sun<esc>", &find);
        assert_eq!(effects, [], "nothing typed shows, and Esc has nothing to clear");
        let effects = press_all(&mut vim, text, &mut at, "/sun<enter>", &find);
        assert_eq!(effects, [Effect::Cursor(4), Effect::Searched { pattern: "sun".into(), match_case: false, all: true }]);
        let mut vim = Vim::new();
        vim.set_config(&config("set hlsearch incsearch"));
        let mut at = 0;
        assert!(matches!(press_all(&mut vim, text, &mut at, "/s", &find)[..], [Effect::SearchTyping { all: true, .. }]));
    }

    /// `:noh` (`:nohlsearch`) clears the highlights, no longer refused; `n` brings them back.
    #[test]
    fn nohlsearch_clears_the_highlights() {
        let text = "one sun two sun";
        let find = bytes_matcher(text);
        let mut vim = Vim::new();
        let mut at = 0;
        press_all(&mut vim, text, &mut at, "/sun<enter>", &find);
        assert_eq!(press_all(&mut vim, text, &mut at, ":noh<enter>", &find), [Effect::SearchCleared { back: false }]);
        assert_eq!(press_all(&mut vim, text, &mut at, ":nohlsearch<enter>", &find), [Effect::SearchCleared { back: false }]);
        assert!(matches!(press_all(&mut vim, text, &mut at, "n", &find)[..], [Effect::Cursor(12), Effect::Searched { all: true, .. }]));
        // `:no` is still `:noremap`, refused.
        assert!(matches!(&press_all(&mut vim, text, &mut at, ":no<enter>", &find)[..], [Effect::Notice(n)] if n.contains("mappings")));
    }

    /// A bare Esc in Normal mode clears the highlights as `:noh` does, again and again; `n` brings
    /// them back. An Esc that cancels something pending (an operator, a count, Visual mode) only
    /// cancels it.
    #[test]
    fn escape_in_normal_mode_clears_the_highlights() {
        let text = "one sun two sun";
        let find = bytes_matcher(text);
        let mut vim = Vim::new();
        let mut at = 0;
        press_all(&mut vim, text, &mut at, "/sun<enter>", &find);
        assert_eq!(press_all(&mut vim, text, &mut at, "<esc>", &find), [Effect::SearchCleared { back: false }]);
        assert_eq!(press_all(&mut vim, text, &mut at, "<esc>", &find), [Effect::SearchCleared { back: false }]);
        assert!(matches!(press_all(&mut vim, text, &mut at, "n", &find)[..], [Effect::Cursor(12), Effect::Searched { all: true, .. }]));
        assert_eq!(press_all(&mut vim, text, &mut at, "d<esc>", &find), [], "Esc drops the operator only");
        assert_eq!(press_all(&mut vim, text, &mut at, "3<esc>", &find), [], "and the count");
        assert!(!press_all(&mut vim, text, &mut at, "v<esc>", &find).contains(&Effect::SearchCleared { back: false }), "and Visual mode");
    }

    /// An operator over a search: `d/word<Enter>` deletes up to the match, `c?` and `y/` work on
    /// theirs, `.` repeats it, and Esc in the pattern drops the operator.
    #[test]
    fn an_operator_takes_a_search() {
        assert_eq!(run("|one two three two", "d/two<enter>"), "|two three two");
        assert_eq!(run("|one two three two", "d/two<enter>."), "|two", "from a match, the next one: Vim's search starts after the caret");
        assert_eq!(run("|a b a b a b", "d/b<enter>."), "|b a b", "`.` deletes up to the next b again");
        assert_eq!(run("one two thr|ee", "c?two<enter>X<esc>"), "one |Xee");
        assert_eq!(run("|a1 a2 a3", "2d/a<enter>"), "|a3", "a count finds the second");
        assert_eq!(run("|one two", "d/two<esc>x"), "|ne two", "Esc drops the operator");
        let mut page = Page::new("|one two");
        page.keys("d/tw");
        assert_eq!(page.vim.status().as_deref(), Some("/tw"));
    }

    /// `dn` or `d/word` before the page's search text is made: the operator waits with the search
    /// and is applied when it lands ([`Vim::resume`]), never dropped while the caret moves alone.
    #[test]
    fn a_search_waiting_for_the_page_keeps_its_operator() {
        let text = "one two three two";
        let not_yet = |_: &str, _: bool, _: usize, _: bool| Found::NotYet;
        let ready = bytes_matcher(text);
        fn cx<'a>(text: &'a str, search: PageSearch<'a>) -> Ctx<'a> {
            Ctx { text, selection: 0..0, clipboard: &|| None, page_lines: 20, page_start: 0, page: None, search: Some(search), rows: None }
        }
        let cx = |search| cx(text, search);
        let mut vim = Vim::new();
        vim.set_search("two");
        assert_eq!(vim.key(&Key::char('d'), &cx(&not_yet)), Some(vec![]));
        assert_eq!(vim.key(&Key::char('n'), &cx(&not_yet)), Some(vec![]), "no caret move without the operator");
        assert!(vim.waiting());
        assert_eq!(vim.status().as_deref(), Some("dn"), "the command shows as pending");
        assert_eq!(
            vim.resume(&cx(&ready)),
            [
                Effect::Clipboard("one ".into()),
                Effect::Edit { range: 0..4, text: String::new() },
                Effect::Cursor(0),
                Effect::Searched { pattern: "two".into(), match_case: false, all: true },
            ]
        );
        assert!(!vim.waiting());
        // `d/word`: the same, after typing the pattern.
        let mut vim = Vim::new();
        for key in parse("d/three") {
            vim.key(&key, &cx(&not_yet));
        }
        assert_eq!(vim.key(&Key::named("enter"), &cx(&not_yet)), Some(vec![]));
        assert!(vim.waiting());
        assert!(matches!(&vim.resume(&cx(&ready))[..], [Effect::Clipboard(c), Effect::Edit { range, .. }, Effect::Cursor(0), Effect::Searched { .. }] if c == "one two " && *range == (0..8)));
        // A count waits too: `2n` lands on the second match.
        let mut vim = Vim::new();
        vim.set_search("two");
        vim.key(&Key::char('2'), &cx(&not_yet));
        vim.key(&Key::char('n'), &cx(&not_yet));
        assert!(matches!(vim.resume(&cx(&ready))[..], [Effect::Cursor(14), Effect::Searched { .. }]));
        // A key the host didn't resume first gives the waiting search up.
        let mut vim = Vim::new();
        vim.set_search("two");
        vim.key(&Key::char('d'), &cx(&not_yet));
        vim.key(&Key::char('n'), &cx(&not_yet));
        vim.key(&Key::char('l'), &cx(&ready));
        assert!(!vim.waiting());
        assert_eq!(vim.resume(&cx(&ready)), []);
        assert_eq!(vim.status(), None);
        // So does a click elsewhere (`cancel_waiting`): `d` and `n` go.
        vim.key(&Key::char('d'), &cx(&not_yet));
        vim.key(&Key::char('n'), &cx(&not_yet));
        vim.cancel_waiting();
        assert!(!vim.waiting());
        assert_eq!(vim.status(), None);
        assert_eq!(vim.key(&Key::char('l'), &cx(&ready)), Some(vec![Effect::Cursor(1)]), "no `d` left over");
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
            search: None,
            rows: None,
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
        let cx = Ctx { text: "- a\n- b", selection: 4..4, clipboard: &clip, page_lines: 20, page_start: 0, page: None, search: None, rows: None };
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

    fn notices(page: &Page) -> Vec<String> {
        page.said
            .iter()
            .filter_map(|e| match e {
                Effect::Notice(n) => Some(n.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn without_an_escape_in_the_writers_config_jk_is_typed() {
        let mut page = Page::new("Het i|s").timed();
        page.keys("A natuurlijk niet");
        assert_eq!(page.shown(), "Het is natuurlijk niet|");
        assert_eq!(page.vim.mode(), Mode::Insert);
    }

    #[test]
    fn the_writers_escape_leaves_insert_mode_taking_back_its_first_keys() {
        let mut page = Page::new("on|e").vimrc("inoremap jk <Esc>").timed();
        page.keys("A twojk");
        assert_eq!(page.shown(), "one tw|o");
        assert_eq!(page.vim.mode(), Mode::Normal);
        // `.` repeats what was typed, without the `j`.
        page.keys(".");
        assert_eq!(page.shown(), "one two tw|o");
        // Three keys, and two escapes at once.
        let mut page = Page::new("|").vimrc("inoremap jj <Esc>\ninoremap kjl <Esc>").timed();
        page.keys("ikj okjl");
        assert_eq!(page.shown(), "kj |o");
        assert_eq!(page.vim.mode(), Mode::Normal);
        page.keys("ajj");
        assert_eq!(page.shown(), "kj |o");
        assert_eq!(page.vim.mode(), Mode::Normal);
    }

    #[test]
    fn the_escapes_keys_must_come_in_time_and_in_a_row() {
        // Slower than `timeoutlen`, the `k` is typed.
        let mut page = Page::new("|").vimrc("set timeoutlen=500\ninoremap jk <Esc>").timed();
        page.keys("ij");
        page.wait(600).keys("k");
        assert_eq!(page.shown(), "jk|");
        assert_eq!(page.vim.mode(), Mode::Insert);
        // Within it, they leave.
        page.wait(450).keys("jk");
        assert_eq!(page.shown(), "j|k");
        assert_eq!(page.vim.mode(), Mode::Normal);
        // `notimeout`: as long as it takes.
        let mut page = Page::new("|").vimrc("set notimeout\ninoremap jk <Esc>").timed();
        page.keys("ij");
        page.wait(60_000).keys("k");
        assert_eq!(page.vim.mode(), Mode::Normal);
        // The caret moved between the keys (a click): the `k` is typed.
        let mut page = Page::new("|").vimrc("inoremap jk <Esc>").timed();
        page.keys("iaj");
        page.selection = 1..1;
        page.keys("k");
        assert_eq!(page.shown(), "ak|j");
        assert_eq!(page.vim.mode(), Mode::Insert);
    }

    #[test]
    fn missing_commands_are_refused_by_name_and_run_nothing() {
        let refused = |marked: &str, keys: &str| {
            let mut page = Page::new(marked);
            page.keys(keys);
            assert_eq!(page.vim.mode(), Mode::Normal, "{keys}");
            assert_eq!(page.vim.status(), None, "{keys}: nothing pending");
            (page.shown(), notices(&page))
        };
        let says = |what: &str| format!("pile's Vim doesn't have {what} yet");
        // A register and the command it was for: `"ayy` used to type `yy` in Insert mode.
        assert_eq!(
            refused("|one\ntwo", "\"ayyj\"ap"),
            ("one\n|two".into(), vec![says("registers (\"a)"), says("registers (\"a)")])
        );
        assert_eq!(refused("|one\ntwo", "\"_dd"), ("|one\ntwo".into(), vec![says("registers (\"_)")]));
        assert_eq!(refused("one |two", "ma'a`a"), ("one |two".into(), vec![says("marks (ma)"), says("marks ('a)"), says("marks (`a)")]));
        assert_eq!(refused("one |two", "@a"), ("one |two".into(), vec![says("macros (@a)")]));
        // Recording would have run the keys anyway; the `q` that ends it is no new recording.
        assert_eq!(refused("|abc", "qaxq"), ("|bc".into(), vec![says("macros (qa)"), says("macros (q)")]));
        // An operator pile lacks swallows its motion or object.
        assert_eq!(refused("|one two", "gUiw"), ("|one two".into(), vec![says("case operators (gU)")]));
        assert_eq!(refused("|one two", "=apx"), ("|ne two".into(), vec![says("reindenting (=)")]));
        assert_eq!(refused("|one two", "dis"), ("|one two".into(), vec![says("sentence objects (is)")]));
        for (keys, what) in [
            ("R", "Replace mode (R)"),
            ("U", "undoing a whole line (U)"),
            ("H", "screen-line motions (H)"),
            (")", "sentence motions ())"),
            ("zz", "scrolling and folds (zz)"),
            ("<c-v>", "Visual Block mode (Ctrl-V)"),
            ("<c-a>", "adding to numbers (Ctrl-A)"),
            ("<c-o>", "the jump list (Ctrl-O)"),
            ("gv", "reselecting (gv)"),
            ("gp", "gp"),
            ("Zx", "Zx"),
        ] {
            assert_eq!(refused("one |two", keys), ("one |two".into(), vec![says(what)]), "{keys}");
        }
        // In Visual mode, `:w part.md` used to run as `w`, Space and `d` (deleting the selection).
        assert_eq!(
            refused("|one two", "vl:w part.md<enter>"),
            ("o|ne two".into(), vec![says("writing to another file (:'<,'>w part.md)")])
        );
        // Ex commands, by name; one pile doesn't know, by its own.
        for (line, what) in [
            ("s/a/b/", "substitute (:s/a/b/)"),
            ("%s/one/1/g", "substitute (:%s/one/1/g)"),
            ("g/x/d", "global commands (:g/x/d)"),
            ("w part.md", "writing to another file (:w part.md)"),
            ("set nu", "options (:set nu)"),
            ("!ls", "shell commands (:!ls)"),
            ("qa", "quitting every window (:qa)"),
            ("frobnicate", ":frobnicate"),
        ] {
            assert_eq!(refused("one |two", &format!(":{line}<enter>")), ("one |two".into(), vec![says(what)]), "{line}");
        }
    }

    #[test]
    fn the_clipboards_registers_are_the_clipboard() {
        let mut page = Page::new("|one");
        page.keys("\"+yy\"*p");
        assert_eq!(page.shown(), "one\n|one");
        assert!(page.said.is_empty());
    }

    #[test]
    fn quitting_saves_and_closes_and_q_bang_says_why_it_does_nothing() {
        let said = |keys: &str| {
            let mut page = Page::new("|one");
            page.keys(keys);
            assert_eq!(page.shown(), "|one", "{keys}");
            page.said
        };
        let close = vec![Effect::Save, Effect::Close];
        for keys in [":q<enter>", ":wq<enter>", ":x<enter>", ":wq!<enter>", ":quit<enter>", "ZZ"] {
            assert_eq!(said(keys), close, "{keys}");
        }
        for keys in [":w<enter>", ":w!<enter>", ":up<enter>", ":wa<enter>"] {
            assert_eq!(said(keys), [Effect::Save], "{keys}");
        }
        assert_eq!(said(":q!<enter>"), [Effect::Notice(KEEPS_EVERYTHING.into())]);
        assert_eq!(
            said("ZQ"),
            [Effect::Notice("pile keeps every keystroke, so ZQ has nothing to throw away: u takes changes back, :q closes".into())]
        );
    }

    /// Every missing family's keys are refused, none of them run as another command.
    #[test]
    fn every_missing_family_is_refused() {
        for missing in MISSING {
            let keys = match missing.keys.strip_prefix("Ctrl-") {
                Some(k) => format!("<c-{}>", k.to_lowercase()),
                None if missing.keys.len() == 2 && missing.keys.starts_with(['i', 'a']) => format!("d{}", missing.keys),
                None => missing.keys.replace('<', "<lt>"),
            };
            let name = if missing.takes == Takes::Nothing || missing.takes == Takes::Motion { "" } else { "x" };
            let mut page = Page::new("one |two");
            page.keys(&format!("{keys}{name}"));
            let shown = format!("{}{name}", missing.keys);
            assert_eq!(page.shown(), "one |two", "{}", missing.keys);
            assert_eq!(notices(&page), [format!("pile's Vim doesn't have {} ({shown}) yet", missing.what)], "{}", missing.keys);
        }
    }

    /// Every command the shortcuts list shows runs: typed as the list writes it, where it has
    /// something to work on, it's never refused and does something.
    #[test]
    fn every_listed_command_runs() {
        const TEXT: &str = "alpha three\n\nthe (one) \"two\" 'qu' `ti` [three] {four} <five> six\n- next item\n\nomega three";
        // The caret one character into `word`.
        let on = |word: &str| {
            let at = TEXT.find(word).unwrap_or_else(|| panic!("{word}")) + 1;
            format!("{}|{}", &TEXT[..at], &TEXT[at..])
        };
        for group in COMMANDS {
            for command in group.commands {
                for &keys in command.keys {
                    // Visual mode's U uppercases; Normal mode's is refused.
                    let refused_too = MISSING.iter().any(|m| m.keys == keys) && !(group.title == "Visual mode" && keys == "U");
                    assert!(!refused_too, "{keys} is listed, and refused");
                    let mut typed = keys
                        .replace('<', "<lt>")
                        .replace("{char}", "e")
                        .replace("{text}", "three<enter>")
                        .replace("{line}", "2");
                    typed = match typed.as_str() {
                        "Esc" => "<esc>".into(),
                        "Tab" => "<tab>".into(),
                        "Shift-Tab" => "<shift-tab>".into(),
                        ctrl if ctrl.starts_with("Ctrl-") => format!("<c-{}>", ctrl[5..].to_lowercase()),
                        ex if ex.starts_with(':') => format!("{ex}<enter>"),
                        _ => typed,
                    };
                    // Where it starts, and what comes before and after it.
                    let object = keys.chars().nth(1).filter(|_| group.title.starts_with("Text objects"));
                    let marked = match object {
                        Some('"') => on("two"),
                        Some('\'') => on("qu"),
                        Some('`') => on("ti"),
                        Some('(' | 'b') => on("one"),
                        Some('{' | 'B') => on("four"),
                        Some('<') => on("five"),
                        _ if keys.contains("Tab") => on("next"),
                        _ => on("three]"),
                    };
                    let single_op = keys.len() == 1 && "dcy><".contains(keys);
                    let insert = group.title == "Insert mode";
                    let full = match group.title {
                        "Moving" if matches!(keys, ";" | ",") => format!("fe{typed}"),
                        "Operators" if single_op => format!("{typed}w"),
                        t if t.starts_with("Text objects") => format!("d{typed}"),
                        "Editing" if keys == "." => "x.".into(),
                        "Editing" if keys == "u" => "xu".into(),
                        "Editing" if keys == "Ctrl-R" => "xu<c-r>".into(),
                        "Editing" if matches!(keys, "p" | "P") => format!("yw{typed}"),
                        "Insert mode" if keys.starts_with("Esc") || keys.starts_with("Ctrl-") => format!("iz{typed}"),
                        "Insert mode" => format!("{typed}z<esc>"),
                        "Visual mode" if matches!(keys, "v" | "V") => typed,
                        "Visual mode" if keys == "p" => "ywvlp".into(),
                        "Visual mode" if matches!(keys, "I" | "A") => format!("vl{typed}z<esc>"),
                        "Visual mode" => format!("vl{typed}"),
                        "Search" if matches!(keys, "n" | "N") => format!("/three<enter>{typed}"),
                        _ => typed,
                    };
                    let mut page = Page::new(&marked);
                    page.keys(&full);
                    let refused: Vec<&Effect> = page.all.iter().filter(|e| matches!(e, Effect::Notice(_))).collect();
                    assert!(refused.is_empty(), "{keys} ({full}): {refused:?}");
                    assert!(!page.all.is_empty(), "{keys} ({full}) did nothing");
                    if insert {
                        assert!(page.text.contains('z'), "{keys} ({full}): nothing typed");
                        assert_eq!(page.vim.mode(), Mode::Normal, "{keys} ({full})");
                    }
                }
            }
        }
    }
}
