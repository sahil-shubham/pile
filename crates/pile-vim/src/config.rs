//! The writer's own Vim config, as far as pile's Vim follows it: the Insert-mode mappings that leave
//! Insert mode (`inoremap jk <Esc>`) and how long their keys may wait for each other
//! (`timeoutlen`), and whether a search's matches stay highlighted (`hlsearch`) and highlight while
//! the pattern is typed (`incsearch`). pile has no setting of its own for these: whoever leaves
//! Insert mode with `jk` has said so in their editor's config already, and whoever hasn't can type
//! `jk` inside a word ("natuurlijk") without leaving it.
//!
//! `hlsearch` and `incsearch` are taken only where a config says them: a `set nohlsearch` (or
//! `vim.opt.hlsearch = false`, VSCodeVim's `"vim.hlsearch": false`) turns the highlights off, and
//! with nothing said both are on ([`HLSEARCH`], [`INCSEARCH`]), as in Neovim and as ⌘F highlights
//! every match while its query is typed. Vim's own defaults (both off, with a vimrc) aren't taken
//! from a vimrc that doesn't mention them: pile's search shows its matches the one way whichever
//! key opened it. Two editors that disagree: on wins, as every editor's escapes count.
//!
//! Read in this order, each editor's files as that editor finds them (the first candidate that
//! exists):
//!
//! - Vim: `~/.vimrc`, `~/.vim/vimrc`, `$XDG_CONFIG_HOME/vim/vimrc`, with the files they `source`;
//! - Neovim: `$XDG_CONFIG_HOME/nvim/init.lua` or `init.vim`, with the Lua modules of that folder
//!   they `require` and, under LazyVim (`lazyvim.json`), the `lua/config/` files LazyVim loads on
//!   its own and its `timeoutlen` of 300 ms;
//! - IdeaVim: `~/.ideavimrc`, `$XDG_CONFIG_HOME/ideavim/ideavimrc`;
//! - Obsidian's Vimrc Support plugin: `.obsidian.vimrc` in the pile;
//! - VSCodeVim, in VS Code and its forks: `vim.insertModeKeyBindings` and `vim.timeout`;
//! - Zed: insert-mode bindings in `keymap.json`.
//!
//! Every editor's escapes count, since the writer's hands carry all of them; a sequence two of them
//! map waits as long as the more patient one lets it. Inside one editor the last word wins, as it
//! does there: a later mapping of the same keys to something else, an `iunmap`, `imapclear`.
//!
//! Only mappings of two or three plain keys to Esc (`<Esc>`, `<C-[>`, `<C-c>`, optionally
//! followed by `` `^ ``) are taken; any other mapping is left to its editor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::abbrev;

/// Vim's default `timeoutlen`.
pub const TIMEOUTLEN: u64 = 1000;
/// Whether a search's matches stay highlighted when no config says (`hlsearch`).
pub const HLSEARCH: bool = true;
/// Whether a search's matches highlight while its pattern is typed when no config says
/// (`incsearch`).
pub const INCSEARCH: bool = true;
/// LazyVim's `timeoutlen` (`opt.timeoutlen = vim.g.vscode and 1000 or 300`, its `options.lua`).
const LAZYVIM_TIMEOUTLEN: u64 = 300;
/// Files larger than this aren't config.
const LARGEST: u64 = 1 << 20;
/// How deep `source` and `require` are followed.
const DEPTH: usize = 16;

/// What pile's Vim takes from the writer's config.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Key sequences that leave Insert mode.
    pub escapes: Vec<Escape>,
    /// Every file read, and every file a `source` or `require` (or LazyVim) names, there or not:
    /// to notice one changing, appearing or going.
    pub files: Vec<PathBuf>,
    /// `hlsearch`, where a config sets it.
    pub hlsearch: Option<bool>,
    /// `incsearch`, where a config sets it.
    pub incsearch: Option<bool>,
}

impl Config {
    /// Whether a search's matches stay highlighted after it (`hlsearch`).
    pub fn hlsearch(&self) -> bool {
        self.hlsearch.unwrap_or(HLSEARCH)
    }

    /// Whether a search's matches highlight while its pattern is typed (`incsearch`).
    pub fn incsearch(&self) -> bool {
        self.incsearch.unwrap_or(INCSEARCH)
    }
}

/// Keys typed in Insert mode that leave it, as `inoremap jk <Esc>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Escape {
    /// The keys, two or three characters (`jk`).
    pub keys: String,
    /// How long each key may wait for the next (`timeoutlen`); `None` with `notimeout`: forever.
    pub timeout: Option<Duration>,
    /// The file it came from.
    pub from: PathBuf,
}

/// Where config is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`, else `~/.config`.
    pub config_home: PathBuf,
    /// The pile's folder, for Obsidian's `.obsidian.vimrc`.
    pub pile: Option<PathBuf>,
}

/// How a file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Vimscript,
    Lua,
    /// VS Code's `settings.json` (JSON with comments).
    VsCode,
    /// Zed's `keymap.json` (JSON with comments).
    Zed,
}

impl Places {
    /// From the environment: `$HOME` and `$XDG_CONFIG_HOME`.
    pub fn from_env(pile: Option<PathBuf>) -> Option<Places> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        Some(Places { home, config_home, pile })
    }

    fn nvim(&self) -> PathBuf {
        self.config_home.join("nvim")
    }

    /// Each editor: the files it would read first, in its order of preference.
    fn editors(&self) -> Vec<Vec<(PathBuf, Syntax)>> {
        use Syntax::*;
        let h = &self.home;
        let c = &self.config_home;
        let nvim = self.nvim();
        let mut editors = vec![
            vec![(h.join(".vimrc"), Vimscript), (h.join(".vim/vimrc"), Vimscript), (c.join("vim/vimrc"), Vimscript)],
            vec![(nvim.join("init.lua"), Lua), (nvim.join("init.vim"), Vimscript)],
            vec![(h.join(".ideavimrc"), Vimscript), (c.join("ideavim/ideavimrc"), Vimscript)],
        ];
        if let Some(pile) = &self.pile {
            editors.push(vec![(pile.join(".obsidian.vimrc"), Vimscript)]);
        }
        for app in ["Code", "Code - Insiders", "Cursor", "VSCodium", "Windsurf"] {
            editors.push(vec![(h.join("Library/Application Support").join(app).join("User/settings.json"), VsCode)]);
        }
        editors.push(vec![(c.join("zed/keymap.json"), Zed)]);
        editors
    }

    /// Every file that could hold config, there or not, so a change to one, or one appearing,
    /// can be noticed (with `Config::files`, the files they lead to).
    pub fn candidates(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.editors().into_iter().flatten().map(|(p, _)| p).collect();
        paths.push(self.nvim().join("lazyvim.json"));
        paths
    }
}

impl Config {
    /// Reads the config at `places`.
    pub fn load(places: &Places) -> Config {
        let mut config = Config::default();
        let nvim = places.nvim();
        for (n, editor) in places.editors().into_iter().enumerate() {
            let Some((path, syntax)) = editor.into_iter().find(|(p, _)| p.is_file()) else {
                continue;
            };
            let neovim = n == 1;
            let lazyvim = neovim && nvim.join("lazyvim.json").is_file();
            let timeoutlen = if lazyvim { LAZYVIM_TIMEOUTLEN } else { TIMEOUTLEN };
            let mut reading = Reading::new(timeoutlen, Some(&places.home));
            let lua_dir = neovim.then(|| nvim.join("lua"));
            reading.file(&path, syntax, lua_dir.as_deref(), &mut config.files, 0);
            if lazyvim {
                // LazyVim loads these itself, without a `require` in init.lua.
                for name in ["options", "keymaps", "autocmds"] {
                    let path = nvim.join("lua/config").join(format!("{name}.lua"));
                    reading.file(&path, Syntax::Lua, lua_dir.as_deref(), &mut config.files, 0);
                }
            }
            config.add(reading);
        }
        config
    }

    /// The escapes and options in one file's text, read as `syntax` (a file it sources or
    /// requires isn't followed): for tests, and for a writing session's `vimrc:`.
    pub fn parse(syntax: Syntax, text: &str, from: &Path) -> Config {
        let mut reading = Reading::new(TIMEOUTLEN, None);
        reading.text(syntax, text, from, None, &mut Vec::new(), DEPTH);
        let mut config = Config::default();
        config.add(reading);
        config
    }

    /// Takes one editor's escapes and options, as it ended up.
    fn add(&mut self, reading: Reading) {
        let timeout = reading.timeout.then(|| Duration::from_millis(reading.timeoutlen));
        for (keys, from) in reading.escapes {
            match self.escapes.iter_mut().find(|e| e.keys == keys) {
                Some(e) => {
                    e.timeout = match (e.timeout, timeout) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        _ => None,
                    }
                }
                None => self.escapes.push(Escape { keys, timeout, from }),
            }
        }
        // On wins between editors.
        let either = |a: Option<bool>, b: Option<bool>| match (a, b) {
            (Some(a), Some(b)) => Some(a || b),
            (a, b) => a.or(b),
        };
        self.hlsearch = either(self.hlsearch, reading.hlsearch);
        self.incsearch = either(self.incsearch, reading.incsearch);
    }
}

/// One editor's config being read: its Insert-mode escapes so far, its timeout and the search
/// options it set.
struct Reading {
    escapes: Vec<(String, PathBuf)>,
    timeoutlen: u64,
    timeout: bool,
    /// Where `~` is.
    home: Option<PathBuf>,
    /// The files read so far, each once.
    read: Vec<PathBuf>,
    hlsearch: Option<bool>,
    incsearch: Option<bool>,
}

/// Notes `path` among the files to watch.
fn watch(files: &mut Vec<PathBuf>, path: &Path) {
    if !files.iter().any(|f| f == path) {
        files.push(path.to_path_buf());
    }
}

/// What a line or a call of config says, as far as escapes and search options go.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// An Insert-mode mapping of plain keys: to Esc, or to anything else.
    Map { keys: String, escape: bool },
    Unmap(String),
    /// `imapclear`.
    Clear,
    TimeoutLen(u64),
    Timeout(bool),
    /// `set hlsearch`, `set noincsearch`; `None`: `set invhlsearch`, `set hlsearch!` (the other way).
    Search(Flag, Option<bool>),
    /// `source path`, as written.
    Source(String),
    /// `require("module")`.
    Require(String),
}

/// A search option ([`Item::Search`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    HlSearch,
    IncSearch,
}

impl Reading {
    fn new(timeoutlen: u64, home: Option<&Path>) -> Self {
        Reading {
            escapes: Vec::new(),
            timeoutlen,
            timeout: true,
            hlsearch: None,
            incsearch: None,
            home: home.map(Path::to_path_buf),
            read: Vec::new(),
        }
    }

    /// Reads `path` once per editor (`read`), and notes it in `files`, there or not, so its
    /// appearing, changing or going is noticed.
    fn file(&mut self, path: &Path, syntax: Syntax, lua_dir: Option<&Path>, files: &mut Vec<PathBuf>, depth: usize) {
        watch(files, path);
        if depth > DEPTH || self.read.iter().any(|f| f == path) {
            return;
        }
        let Some(text) = std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= LARGEST)
            .and_then(|_| std::fs::read_to_string(path).ok())
        else {
            return;
        };
        self.read.push(path.to_path_buf());
        self.text(syntax, &text, path, lua_dir, files, depth);
    }

    fn text(&mut self, syntax: Syntax, text: &str, from: &Path, lua_dir: Option<&Path>, files: &mut Vec<PathBuf>, depth: usize) {
        let items = match syntax {
            Syntax::Vimscript => vimscript(text),
            Syntax::Lua => lua(text),
            Syntax::VsCode => {
                self.vscode(text, from);
                return;
            }
            Syntax::Zed => {
                self.zed(text, from);
                return;
            }
        };
        let dir = from.parent().unwrap_or(Path::new("/"));
        for item in items {
            match item {
                Item::Map { keys, escape } => {
                    self.escapes.retain(|(k, _)| *k != keys);
                    if escape {
                        self.escapes.push((keys, from.to_path_buf()));
                    }
                }
                Item::Unmap(keys) => self.escapes.retain(|(k, _)| *k != keys),
                Item::Clear => self.escapes.clear(),
                Item::TimeoutLen(ms) => self.timeoutlen = ms,
                Item::Timeout(on) => self.timeout = on,
                Item::Search(flag, on) => {
                    let (slot, default) = match flag {
                        Flag::HlSearch => (&mut self.hlsearch, HLSEARCH),
                        Flag::IncSearch => (&mut self.incsearch, INCSEARCH),
                    };
                    *slot = Some(on.unwrap_or(!slot.unwrap_or(default)));
                }
                Item::Source(path) => {
                    let Some(path) = expand(&path, dir, self.home.as_deref()) else { continue };
                    let syntax = if path.extension().is_some_and(|e| e == "lua") { Syntax::Lua } else { Syntax::Vimscript };
                    self.file(&path, syntax, lua_dir, files, depth + 1);
                }
                Item::Require(module) => {
                    let Some(lua_dir) = lua_dir else { continue };
                    let base = lua_dir.join(module.replace('.', "/"));
                    let candidates = [base.with_extension("lua"), base.join("init.lua")];
                    // Both are where Neovim would look: either appearing is a change.
                    for candidate in &candidates {
                        watch(files, candidate);
                    }
                    if let Some(path) = candidates.iter().find(|p| p.is_file()) {
                        self.file(path, Syntax::Lua, Some(lua_dir), files, depth + 1);
                    }
                }
            }
        }
    }

    /// VSCodeVim's `vim.insertModeKeyBindings` (and `…NonRecursive`): `{"before": ["j", "k"],
    /// "after": ["<Esc>"]}`, or `"commands": ["extension.vim_escape"]`; `vim.timeout`;
    /// `vim.hlsearch` and `vim.incsearch`.
    fn vscode(&mut self, text: &str, from: &Path) {
        let Some(settings) = jsonc(text) else { return };
        if let Some(ms) = settings.get("vim.timeout").and_then(serde_json::Value::as_u64) {
            self.timeoutlen = ms;
        }
        let flag = |key: &str| settings.get(key).and_then(serde_json::Value::as_bool);
        self.hlsearch = flag("vim.hlsearch").or(self.hlsearch);
        self.incsearch = flag("vim.incsearch").or(self.incsearch);
        for key in ["vim.insertModeKeyBindings", "vim.insertModeKeyBindingsNonRecursive"] {
            for binding in settings.get(key).and_then(|b| b.as_array()).into_iter().flatten() {
                let strings = |field: &str| -> Option<Vec<String>> {
                    let list = binding.get(field)?.as_array()?;
                    list.iter()
                        .map(|v| v.as_str().map(str::to_owned).or_else(|| v.get("command")?.as_str().map(str::to_owned)))
                        .collect()
                };
                let Some(keys) = strings("before").and_then(|b| plain_keys(&b.concat()).filter(|_| b.iter().all(|k| k.chars().count() == 1))) else {
                    continue;
                };
                let escape = match (strings("after"), strings("commands")) {
                    (Some(after), _) if after.len() == 1 => escape_rhs(&after[0]),
                    (None, Some(commands)) if commands.len() == 1 => commands[0] == "extension.vim_escape",
                    _ => false,
                };
                self.escapes.retain(|(k, _)| *k != keys);
                if escape {
                    self.escapes.push((keys, from.to_path_buf()));
                }
            }
        }
    }

    /// Zed's bindings in a context with `vim_mode == insert`: `"j k": "vim::NormalBefore"` (or
    /// `vim::SwitchToNormalMode`, or `["workspace::SendKeystrokes", "escape"]`).
    fn zed(&mut self, text: &str, from: &Path) {
        let Some(sections) = jsonc(text) else { return };
        for section in sections.as_array().into_iter().flatten() {
            let context = section.get("context").and_then(|c| c.as_str()).unwrap_or_default();
            let insert = context.split("&&").any(|part| part.split_whitespace().collect::<String>() == "vim_mode==insert");
            if !insert {
                continue;
            }
            for (stroke, action) in section.get("bindings").and_then(|b| b.as_object()).into_iter().flatten() {
                let strokes: Vec<&str> = stroke.split_whitespace().collect();
                if strokes.iter().any(|s| s.chars().count() != 1) {
                    continue;
                }
                let Some(keys) = plain_keys(&strokes.concat()) else { continue };
                let escape = match action {
                    serde_json::Value::String(a) => matches!(a.as_str(), "vim::NormalBefore" | "vim::SwitchToNormalMode"),
                    serde_json::Value::Array(a) => {
                        a.first().and_then(|v| v.as_str()) == Some("workspace::SendKeystrokes")
                            && a.get(1).and_then(|v| v.as_str()) == Some("escape")
                    }
                    _ => false,
                };
                self.escapes.retain(|(k, _)| *k != keys);
                if escape {
                    self.escapes.push((keys, from.to_path_buf()));
                }
            }
        }
    }
}

/// `~` and `$HOME` as `home`, and paths relative to the file that names them (`dir`).
fn expand(path: &str, dir: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let path = path.trim();
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("$HOME/")) {
        Some(rest) => home.map(|home| home.join(rest)),
        None => Some(dir.join(path)),
    }
}

/// Two or three plain keys: no `<…>` key names, no blanks.
fn plain_keys(lhs: &str) -> Option<String> {
    let n = lhs.chars().count();
    ((2..=3).contains(&n) && !lhs.contains('<') && !lhs.chars().any(|c| c.is_whitespace() || c.is_control()))
        .then(|| lhs.to_owned())
}

/// Whether a mapping's right-hand side is Esc: `<Esc>`, `<C-[>` or `<C-c>`, alone or followed by
/// `` `^ `` (back to where Insert mode stopped). A `"` comment after it counts as nothing, though
/// Vim reads it as keys.
fn escape_rhs(rhs: &str) -> bool {
    let lower = rhs.trim().to_ascii_lowercase();
    ["<esc>", "<c-[>", "<c-c>", "\u{1b}"].iter().any(|esc| {
        lower.strip_prefix(esc).is_some_and(|rest| {
            rest.is_empty()
                || rest == "`^"
                || rest.starts_with(char::is_whitespace) && rest.trim_start().starts_with('"')
        })
    })
}

// ---- Vimscript ------------------------------------------------------------------------------

/// The items in Vimscript: Insert-mode maps, unmaps, `set` and `let` of the timeout, `source`, and
/// Lua in `lua` lines and `lua << EOF` blocks.
fn vimscript(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    // Lines starting with `\` continue the one before.
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match line.trim_start().strip_prefix('\\') {
            Some(rest) if !lines.is_empty() => lines.last_mut().unwrap().push_str(rest),
            _ => lines.push(line.to_owned()),
        }
    }
    let mut lines = lines.into_iter();
    while let Some(line) = lines.next() {
        let line = line.trim().trim_start_matches(':').trim_start();
        if line.starts_with('"') || line.starts_with('#') {
            continue;
        }
        // `lua << EOF` … `EOF` (the marker defaults to `.`).
        if let Some(rest) = line.strip_prefix("lua").and_then(|r| r.trim_start().strip_prefix("<<")) {
            let marker = rest.split_whitespace().rfind(|w| *w != "trim").unwrap_or(".");
            let block: Vec<String> = lines.by_ref().take_while(|l| l.trim() != marker).collect();
            items.extend(lua(&block.join("\n")));
            continue;
        }
        if let Some(code) = line.strip_prefix("lua ") {
            items.extend(lua(code));
            continue;
        }
        for command in split_bar(line) {
            items.extend(vim_command(command.trim().trim_start_matches(':').trim_start()));
        }
    }
    items
}

/// A line's commands, split at `|` (not `\|`).
fn split_bar(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            parts.push(&line[start..i]);
            start = i + 1;
        }
    }
    parts.push(&line[start..]);
    parts
}

fn vim_command(command: &str) -> Vec<Item> {
    let (name, rest) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
    if abbrev(name, "set", 2) || abbrev(name, "setglobal", 4) {
        return set(rest.trim_start());
    }
    one_command(name, rest.trim_start()).into_iter().collect()
}

/// A command that says one thing (any but `set`).
fn one_command(name: &str, rest: &str) -> Option<Item> {
    let bang = name.strip_suffix('!');
    let insert_map = abbrev(name, "imap", 2)
        || abbrev(name, "inoremap", 3)
        || bang.is_some_and(|b| b == "map" || abbrev(b, "noremap", 2));
    if insert_map {
        return mapping(rest);
    }
    if abbrev(name, "iunmap", 2) || bang.is_some_and(|b| abbrev(b, "unmap", 3)) {
        let (rest, _) = map_args(rest);
        return plain_keys(rest.split_whitespace().next()?).map(Item::Unmap);
    }
    if abbrev(name, "imapclear", 5) || bang.is_some_and(|b| abbrev(b, "mapclear", 4)) {
        return Some(Item::Clear);
    }
    if name == "let" {
        let assignment: String = rest.split('"').next().unwrap_or_default().split_whitespace().collect();
        let value = ["&timeoutlen=", "&tm=", "&g:timeoutlen=", "&g:tm="]
            .iter()
            .find_map(|p| assignment.strip_prefix(p))?;
        return value.parse().ok().map(Item::TimeoutLen);
    }
    if abbrev(name, "source", 2) {
        return (!rest.is_empty()).then(|| Item::Source(rest.to_owned()));
    }
    None
}

/// A map command's special arguments taken off: the rest, and whether `<expr>` was among them.
fn map_args(mut rest: &str) -> (&str, bool) {
    let mut expr = false;
    loop {
        let arg = ["<buffer>", "<nowait>", "<silent>", "<special>", "<script>", "<expr>", "<unique>"]
            .into_iter()
            .find(|a| rest.get(..a.len()).is_some_and(|s| s.eq_ignore_ascii_case(a)));
        match arg {
            Some(a) => {
                expr |= a == "<expr>";
                rest = rest[a.len()..].trim_start();
            }
            None => return (rest, expr),
        }
    }
}

/// `inoremap <silent> jk <Esc>`'s arguments.
fn mapping(rest: &str) -> Option<Item> {
    let (rest, expr) = map_args(rest);
    let (lhs, rhs) = rest.split_once(char::is_whitespace)?;
    let rhs = rhs.trim_start();
    if rhs.is_empty() {
        // `imap jk` lists the mapping.
        return None;
    }
    let keys = plain_keys(lhs)?;
    Some(Item::Map { keys, escape: !expr && escape_rhs(rhs) })
}

/// `set timeoutlen=500`, `set tm=500 notimeout`: the last word on the timeout; `set hlsearch
/// noincsearch`, `set nohls is`, `set invhlsearch`, `set hlsearch!`: the search options.
fn set(rest: &str) -> Vec<Item> {
    let mut timeout = None;
    let mut items = Vec::new();
    for word in rest.split_whitespace() {
        if word.starts_with('"') {
            break;
        }
        let (option, value) = word.split_once(['=', ':']).unwrap_or((word, ""));
        timeout = match option {
            "timeoutlen" | "tm" => value.parse().ok().map(Item::TimeoutLen).or(timeout),
            "timeout" | "to" => Some(Item::Timeout(true)),
            "notimeout" | "noto" => Some(Item::Timeout(false)),
            _ => timeout,
        };
        // `hls`, `nohls`, `invhls`, `hls!`: on, off, the other way.
        let (name, on) = match option.strip_suffix('!').or_else(|| option.strip_prefix("inv")) {
            Some(name) => (name, None),
            None => match option.strip_prefix("no") {
                Some(name) => (name, Some(false)),
                None => (option, Some(true)),
            },
        };
        match name {
            "hlsearch" | "hls" => items.push(Item::Search(Flag::HlSearch, on)),
            "incsearch" | "is" => items.push(Item::Search(Flag::IncSearch, on)),
            _ => {}
        }
    }
    items.extend(timeout);
    items
}

// ---- Lua --------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Str(String),
    Num(f64),
    Name(String),
    P(char),
}

/// Lua's tokens, with comments gone.
fn lex(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = src[i..].chars().next() {
        let rest = &src[i..];
        if c.is_whitespace() {
            i += c.len_utf8();
        } else if let Some(after) = rest.strip_prefix("--") {
            i += 2;
            match long_bracket(after) {
                Some((close, open)) => i += open + after[open..].find(&close).map_or(after.len() - open, |n| n + close.len()),
                None => i += after.find('\n').unwrap_or(after.len()),
            }
        } else if c == '"' || c == '\'' {
            let mut s = String::new();
            let mut chars = rest[1..].char_indices();
            let mut end = rest.len();
            while let Some((n, ch)) = chars.next() {
                match ch {
                    '\\' => match chars.next() {
                        Some((_, 'n')) => s.push('\n'),
                        Some((_, 't')) => s.push('\t'),
                        Some((_, other)) => s.push(other),
                        None => {}
                    },
                    ch if ch == c => {
                        end = 1 + n + 1;
                        break;
                    }
                    '\n' => {
                        end = 1 + n;
                        break;
                    }
                    ch => s.push(ch),
                }
            }
            out.push(Tok::Str(s));
            i += end;
        } else if let Some((close, open)) = long_bracket(rest) {
            let body = &rest[open..];
            let len = body.find(&close).unwrap_or(body.len());
            out.push(Tok::Str(body[..len].strip_prefix('\n').unwrap_or(&body[..len]).to_owned()));
            i += open + (len + close.len()).min(body.len());
        } else if c.is_ascii_digit() {
            let len = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).unwrap_or(rest.len());
            let word = &rest[..len];
            let n = match word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
                Some(hex) => u64::from_str_radix(hex, 16).map(|n| n as f64).unwrap_or(f64::NAN),
                None => word.parse().unwrap_or(f64::NAN),
            };
            out.push(Tok::Num(n));
            i += len;
        } else if c.is_alphabetic() || c == '_' {
            let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            out.push(Tok::Name(rest[..len].to_owned()));
            i += len;
        } else {
            out.push(Tok::P(c));
            i += c.len_utf8();
        }
    }
    out
}

/// A long bracket opening `s` (`[[`, `[==[`): its closer and its own length.
fn long_bracket(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('[')?;
    let level = rest.find(|c| c != '=')?;
    rest[level..].starts_with('[').then(|| (format!("]{}]", "=".repeat(level)), level + 2))
}

/// A Lua value, as far as config needs one.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    Table(Vec<(Option<String>, Value)>),
    Name(String),
    Other,
}

impl Value {
    fn str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    fn field(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Table(entries) => entries.iter().find(|(k, _)| k.as_deref() == Some(name)).map(|(_, v)| v),
            _ => None,
        }
    }

    /// A mode argument: `"i"` or `{ "i", "n" }`.
    fn modes(&self) -> Vec<&str> {
        match self {
            Value::Str(s) => vec![s],
            Value::Table(entries) => entries.iter().filter(|(k, _)| k.is_none()).filter_map(|(_, v)| v.str()).collect(),
            _ => Vec::new(),
        }
    }
}

/// The value of a whole argument's tokens.
fn value(toks: &[Tok]) -> Value {
    match toks {
        [Tok::Str(s)] => Value::Str(s.clone()),
        [Tok::Num(n)] => Value::Num(*n),
        [Tok::Name(b)] if b == "true" || b == "false" => Value::Bool(b == "true"),
        [Tok::Name(n)] => Value::Name(n.clone()),
        [Tok::P('{'), inner @ .., Tok::P('}')] => Value::Table(
            split_top(inner, &[',', ';'])
                .into_iter()
                .filter(|e| !e.is_empty())
                .map(|entry| match entry {
                    [Tok::Name(k), Tok::P('='), v @ ..] => (Some(k.clone()), value(v)),
                    [Tok::P('['), Tok::Str(k), Tok::P(']'), Tok::P('='), v @ ..] => (Some(k.clone()), value(v)),
                    v => (None, value(v)),
                })
                .collect(),
        ),
        _ => Value::Other,
    }
}

/// `toks` split at `seps` outside brackets.
fn split_top<'a>(toks: &'a [Tok], seps: &[char]) -> Vec<&'a [Tok]> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::P('(' | '{' | '[') => depth += 1,
            Tok::P(')' | '}' | ']') => depth -= 1,
            Tok::P(c) if depth == 0 && seps.contains(c) => {
                parts.push(&toks[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&toks[start..]);
    parts
}

/// The tokens between the `(` at `open` and its `)`, and the index after it.
fn parens(toks: &[Tok], open: usize) -> (&[Tok], usize) {
    let mut depth = 0;
    for (i, t) in toks.iter().enumerate().skip(open) {
        match t {
            Tok::P('(') => depth += 1,
            Tok::P(')') => {
                depth -= 1;
                if depth == 0 {
                    return (&toks[open + 1..i], i + 1);
                }
            }
            _ => {}
        }
    }
    (&toks[(open + 1).min(toks.len())..], toks.len())
}

/// The dotted name starting at `i` (`vim.keymap.set`), and the index after it.
fn path_at(toks: &[Tok], i: usize) -> Option<(String, usize)> {
    let Tok::Name(first) = toks.get(i)? else { return None };
    let mut path = first.clone();
    let mut j = i + 1;
    while let (Some(Tok::P('.')), Some(Tok::Name(next))) = (toks.get(j), toks.get(j + 1)) {
        path.push('.');
        path.push_str(next);
        j += 2;
    }
    Some((path, j))
}

const SET_KEYMAP: &str = "vim.keymap.set";
const OPTION_TABLES: [&str; 4] = ["vim.opt", "vim.o", "vim.go", "vim.opt_global"];

/// The items in Lua: `vim.keymap.set` and `vim.api.nvim_set_keymap` for Insert mode (through
/// `local map = vim.keymap.set`, and a `function map(mode, lhs, rhs, opts)` handing its first
/// three on), their deletes, `vim.opt.timeoutlen = …` and `vim.opt.hlsearch = false` (through
/// `local opt = vim.opt`), Vimscript in `vim.cmd`, and `require`.
fn lua(src: &str) -> Vec<Item> {
    let toks = lex(src);
    let mut items = Vec::new();
    let mut aliases: HashMap<String, String> = HashMap::new();
    let resolve = |path: &str, aliases: &HashMap<String, String>| -> String {
        let (head, tail) = path.split_once('.').map_or((path, None), |(h, t)| (h, Some(t)));
        match (aliases.get(head), tail) {
            (Some(target), Some(tail)) => format!("{target}.{tail}"),
            (Some(target), None) => target.clone(),
            (None, _) => path.to_owned(),
        }
    };
    // The function being defined, with its parameters, for wrappers of `vim.keymap.set`.
    let mut function: Option<(String, Vec<String>)> = None;
    let mut i = 0;
    while i < toks.len() {
        // `function map(mode, lhs, rhs, opts)`, `local function map(…)`.
        if toks[i] == Tok::Name("function".into()) {
            if let Some((name, after)) = path_at(&toks, i + 1)
                && toks.get(after) == Some(&Tok::P('('))
            {
                let (params, end) = parens(&toks, after);
                let params = params.iter().filter_map(|t| if let Tok::Name(n) = t { Some(n.clone()) } else { None }).collect();
                function = Some((name, params));
                i = end;
                continue;
            }
            i += 1;
            continue;
        }
        // `local map = vim.keymap.set`, `local opt = vim.opt`.
        if toks[i] == Tok::Name("local".into())
            && let (Some(Tok::Name(name)), Some(Tok::P('='))) = (toks.get(i + 1), toks.get(i + 2))
            && toks.get(i + 3) != Some(&Tok::P('='))
        {
            if let Some((path, after)) = path_at(&toks, i + 3)
                && !matches!(toks.get(after), Some(Tok::P('(' | '{' | '[' | ':')) | Some(Tok::Str(_)))
            {
                aliases.insert(name.clone(), resolve(&path, &aliases));
                i = after;
                continue;
            }
            i += 3;
            continue;
        }
        // A name continuing a longer expression (`x.y` after `.` or `:`) isn't a path's start.
        let starts = i == 0 || !matches!(toks[i - 1], Tok::P('.' | ':'));
        let Some((path, after)) = path_at(&toks, i).filter(|_| starts) else {
            i += 1;
            continue;
        };
        let path = resolve(&path, &aliases);
        match toks.get(after) {
            Some(Tok::P('(')) => {
                let (inner, end) = parens(&toks, after);
                let args: Vec<Value> = split_top(inner, &[',']).into_iter().map(value).collect();
                if path == SET_KEYMAP
                    && let Some((name, params)) = &function
                    && params.len() >= 3
                    && args.iter().take(3).zip(params).all(|(a, p)| *a == Value::Name(p.clone()))
                {
                    aliases.insert(name.clone(), SET_KEYMAP.to_owned());
                }
                items.extend(call(&path, &args));
                // Into the arguments too: a call inside a call (`pcall(require, "x")` aside).
                i = if path == SET_KEYMAP { end } else { after + 1 };
            }
            Some(Tok::Str(s)) => {
                items.extend(call(&path, &[Value::Str(s.clone())]));
                i = after + 1;
            }
            Some(Tok::P('=')) if toks.get(after + 1) != Some(&Tok::P('=')) => {
                let (table, option) = path.rsplit_once('.').unwrap_or(("", &path));
                if OPTION_TABLES.contains(&table) {
                    match (option, toks.get(after + 1)) {
                        ("timeoutlen" | "tm", Some(Tok::Num(n))) if n.is_finite() && *n >= 0. => items.push(Item::TimeoutLen(*n as u64)),
                        ("timeout" | "to", Some(Tok::Name(b))) if b == "true" || b == "false" => items.push(Item::Timeout(b == "true")),
                        ("hlsearch" | "hls", Some(Tok::Name(b))) if b == "true" || b == "false" => {
                            items.push(Item::Search(Flag::HlSearch, Some(b == "true")))
                        }
                        ("incsearch" | "is", Some(Tok::Name(b))) if b == "true" || b == "false" => {
                            items.push(Item::Search(Flag::IncSearch, Some(b == "true")))
                        }
                        _ => {}
                    }
                }
                i = after + 1;
            }
            _ => i = after,
        }
    }
    items
}

/// What a call says.
fn call(path: &str, args: &[Value]) -> Vec<Item> {
    let insert = |mode: &Value| mode.modes().iter().any(|m| m.contains('i') || *m == "!");
    match path {
        SET_KEYMAP | "vim.api.nvim_set_keymap" => {
            let (Some(mode), Some(Value::Str(lhs))) = (args.first(), args.get(1)) else { return Vec::new() };
            if !insert(mode) {
                return Vec::new();
            }
            let Some(keys) = plain_keys(lhs) else { return Vec::new() };
            let expr = args.get(3).and_then(|o| o.field("expr")) == Some(&Value::Bool(true));
            let escape = !expr && args.get(2).and_then(Value::str).is_some_and(escape_rhs);
            vec![Item::Map { keys, escape }]
        }
        "vim.keymap.del" | "vim.api.nvim_del_keymap" => match (args.first(), args.get(1)) {
            (Some(mode), Some(Value::Str(lhs))) if insert(mode) => plain_keys(lhs).map(Item::Unmap).into_iter().collect(),
            _ => Vec::new(),
        },
        "vim.cmd" | "vim.api.nvim_command" | "vim.api.nvim_exec" | "vim.api.nvim_exec2" => {
            args.first().and_then(Value::str).map(vimscript).unwrap_or_default()
        }
        "require" => args.first().and_then(Value::str).map(|m| vec![Item::Require(m.to_owned())]).unwrap_or_default(),
        _ => Vec::new(),
    }
}

// ---- JSON with comments ---------------------------------------------------------------------

/// JSON with `//` and `/* */` comments and trailing commas, as VS Code and Zed write it.
fn jsonc(text: &str) -> Option<serde_json::Value> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // Trailing commas: a `,` with only blanks before a `}` or `]`. Strings are kept as they were.
    let mut cleaned = String::with_capacity(out.len());
    let mut in_string = false;
    let mut escaped = false;
    let bytes: Vec<char> = out.chars().collect();
    for (i, &c) in bytes.iter().enumerate() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            cleaned.push(c);
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        if c == ',' && bytes[i + 1..].iter().find(|c| !c.is_whitespace()).is_some_and(|c| matches!(c, '}' | ']')) {
            continue;
        }
        cleaned.push(c);
    }
    serde_json::from_str(&cleaned).ok()
}

#[cfg(test)]
mod tests;
