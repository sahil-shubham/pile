use super::*;
use std::fs;

fn ms(n: u64) -> Option<Duration> {
    Some(Duration::from_millis(n))
}

/// The escapes `text` declares: keys and timeout.
fn escapes(syntax: Syntax, text: &str) -> Vec<(String, Option<Duration>)> {
    Config::parse(syntax, text, Path::new("/fixture"))
        .escapes
        .into_iter()
        .map(|e| (e.keys, e.timeout))
        .collect()
}

fn keys(syntax: Syntax, text: &str) -> Vec<String> {
    escapes(syntax, text).into_iter().map(|(k, _)| k).collect()
}

#[test]
fn vimscript_insert_mappings_to_esc_in_their_forms() {
    let vimrc = r#"
" Use 'jk' in insert mode as ESC to switch to normal mode
inoremap jk <Esc>
imap jj <esc>
inoremap <silent> kj <C-[>
:ino <buffer><silent> jl <Esc>
inoremap qq <C-c>
noremap! zx <Esc>
inoremap jkl <Esc>`^
inoremap kk <Esc>   " a comment Vim would read as keys
"#;
    assert_eq!(keys(Syntax::Vimscript, vimrc), ["jk", "jj", "kj", "jl", "qq", "zx", "jkl", "kk"]);
}

#[test]
fn vimscript_ignores_what_isnt_a_plain_escape_in_insert_mode() {
    let vimrc = r#"
" inoremap xx <Esc>
nnoremap jk <Esc>
vnoremap jk <Esc>
inoremap <C-j> <Esc>
inoremap jklm <Esc>
inoremap <expr> qq pumvisible() ? "\<C-e>" : "\<Esc>"
inoremap ww <Esc>:w<CR>
inoremap aa <Esc>l
imap jk
"#;
    assert_eq!(keys(Syntax::Vimscript, vimrc), Vec::<String>::new());
}

#[test]
fn vimscript_last_word_wins_within_a_file() {
    let vimrc = "inoremap jk <Esc>\ninoremap jj <Esc>\ninoremap kj <Esc>\ninoremap jk <C-o>\niunmap jj\n";
    assert_eq!(keys(Syntax::Vimscript, vimrc), ["kj"]);
    assert_eq!(keys(Syntax::Vimscript, "inoremap jk <Esc>\nimapclear\ninoremap jj <Esc>"), ["jj"]);
}

#[test]
fn vimscript_timeout() {
    assert_eq!(escapes(Syntax::Vimscript, "inoremap jk <Esc>"), [("jk".into(), ms(1000))]);
    assert_eq!(escapes(Syntax::Vimscript, "set timeoutlen=500\ninoremap jk <Esc>"), [("jk".into(), ms(500))]);
    // The value at the end counts, as Vim reads it when keys are typed; `tm` and a `"` comment.
    assert_eq!(escapes(Syntax::Vimscript, "inoremap jk <Esc>\nset tm=300 \" quick"), [("jk".into(), ms(300))]);
    assert_eq!(escapes(Syntax::Vimscript, "inoremap jk <Esc>\nset notimeout"), [("jk".into(), None)]);
    assert_eq!(escapes(Syntax::Vimscript, "set noto tm=200\nset to\ninoremap jk <Esc>"), [("jk".into(), ms(200))]);
    assert_eq!(escapes(Syntax::Vimscript, "let &timeoutlen = 700\ninoremap jk <Esc>"), [("jk".into(), ms(700))]);
}

#[test]
fn vimscript_bars_continuations_and_embedded_lua() {
    let vimrc = "inoremap jj <Esc>|set tm=400\ninoremap\n    \\ kj <Esc>\nlua vim.keymap.set('i', 'jk', '<Esc>')\nlua << EOF\nvim.keymap.set('i', 'jl', '<Esc>')\nEOF\ninoremap qq <Esc>";
    assert_eq!(
        escapes(Syntax::Vimscript, vimrc),
        [("jj".into(), ms(400)), ("kj".into(), ms(400)), ("jk".into(), ms(400)), ("jl".into(), ms(400)), ("qq".into(), ms(400))]
    );
}

#[test]
fn lua_keymaps_in_their_forms() {
    let init = r#"
-- vim.keymap.set('i', 'xx', '<Esc>')
--[[ vim.keymap.set('i', 'xy', '<Esc>') ]]
vim.keymap.set('i', 'jk', '<Esc>')
vim.keymap.set({ "i", "v" }, "jj", "<esc>", { silent = true, desc = "leave" })
vim.api.nvim_set_keymap('i', 'kj', '<Esc>', { noremap = true })
local map = vim.keymap.set
map("i", "jl", "<Esc>", { desc = "Leave insert" })
local keymap = vim.keymap
keymap.set("i", "qq", [[<C-[>]])
vim.cmd([[inoremap qw <Esc>]])
vim.cmd "inoremap qe <Esc>"
"#;
    assert_eq!(keys(Syntax::Lua, init), ["jk", "jj", "kj", "jl", "qq", "qw", "qe"]);
}

#[test]
fn lua_ignores_other_modes_expressions_and_functions() {
    let init = r#"
local map = vim.keymap.set
map({ "n", "x" }, "j", "v:count == 0 ? 'gj' : 'j'", { expr = true, silent = true })
vim.keymap.set("n", "jk", "<Esc>")
vim.keymap.set("i", "jj", "<Esc>", { expr = true })
vim.keymap.set("i", "kj", function() return "<Esc>" end)
vim.keymap.set("i", "<C-j>", "<Esc>")
"#;
    assert_eq!(keys(Syntax::Lua, init), Vec::<String>::new());
}

#[test]
fn lua_wrapper_functions_deletes_and_options() {
    let init = r#"
local function map(mode, lhs, rhs, opts)
  opts = opts or {}
  vim.keymap.set(mode, lhs, rhs, opts)
end
map("i", "jk", "<Esc>")
map("i", "jj", "<Esc>")
vim.keymap.del("i", "jj")
local opt = vim.opt
opt.timeoutlen = 250
"#;
    assert_eq!(escapes(Syntax::Lua, init), [("jk".into(), ms(250))]);
    assert_eq!(escapes(Syntax::Lua, "vim.o.timeout = false\nvim.keymap.set('i', 'jk', '<Esc>')"), [("jk".into(), None)]);
    assert_eq!(escapes(Syntax::Lua, "vim.cmd('set timeoutlen=150')\nvim.keymap.set('i', 'jk', '<Esc>')"), [("jk".into(), ms(150))]);
}

#[test]
fn vscode_and_zed_settings() {
    let vscode = r#"{
    // VSCodeVim
    "vim.insertModeKeyBindings": [
        { "before": ["j", "k"], "after": ["<Esc>"] },
        { "before": ["j", "j"], "commands": ["extension.vim_escape"] },
        { "before": ["k", "k"], "after": ["<Esc>", "l"] },
        /* not an escape */ { "before": ["<C-j>"], "after": ["<Esc>"] },
    ],
    "vim.timeout": 600,
}"#;
    assert_eq!(escapes(Syntax::VsCode, vscode), [("jk".into(), ms(600)), ("jj".into(), ms(600))]);
    let zed = r#"[
  // Zed
  { "context": "Editor && vim_mode == insert", "bindings": { "j k": "vim::NormalBefore", "j j": ["workspace::SendKeystrokes", "escape"], "k j": "editor::Newline" } },
  { "context": "Editor && vim_mode == normal", "bindings": { "j l": "vim::NormalBefore" } },
]"#;
    // The bindings' order in an object isn't kept.
    let mut zed_keys = keys(Syntax::Zed, zed);
    zed_keys.sort();
    assert_eq!(zed_keys, ["jj", "jk"]);
}

/// A home with editors' config in it, as `Config::load` finds them.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Home { dir: tempfile::tempdir().unwrap() }
    }

    fn write(&self, path: &str, text: &str) -> &Self {
        let path = self.dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    fn places(&self) -> Places {
        let home = self.dir.path().to_path_buf();
        Places { config_home: home.join(".config"), pile: Some(home.join("Pile")), home }
    }

    fn load(&self) -> Vec<(String, Option<Duration>, String)> {
        let root = self.dir.path();
        Config::load(&self.places())
            .escapes
            .into_iter()
            .map(|e| (e.keys, e.timeout, e.from.strip_prefix(root).unwrap().display().to_string()))
            .collect()
    }
}

#[test]
fn nothing_found_means_no_escape() {
    let home = Home::new();
    assert_eq!(home.load(), []);
    home.write(".vimrc", "set number\nset hlsearch\n");
    assert_eq!(home.load(), []);
}

#[test]
fn every_editor_is_read_each_as_it_reads_its_own() {
    let home = Home::new();
    home.write(".vimrc", "inoremap jk <Esc>\n")
        // Vim reads ~/.vimrc and not this.
        .write(".vim/vimrc", "inoremap zz <Esc>\n")
        .write(".config/nvim/init.lua", "require('config.keys')\nrequire 'notes'\n")
        .write(".config/nvim/lua/config/keys.lua", "vim.opt.timeoutlen = 300\nvim.keymap.set('i', 'jj', '<Esc>')\n")
        .write(".config/nvim/lua/notes/init.lua", "vim.keymap.set('i', 'kj', '<Esc>')\n")
        // Neovim reads init.lua, not this.
        .write(".config/nvim/init.vim", "inoremap zx <Esc>\n")
        .write(".ideavimrc", "source ~/.ideavimrc.local\n")
        .write("Pile/.obsidian.vimrc", "imap jl <Esc>\n")
        .write("Library/Application Support/Code/User/settings.json", r#"{"vim.insertModeKeyBindings": [{"before": ["q", "q"], "after": ["<Esc>"]}]}"#)
        .write(".config/zed/keymap.json", r#"[{"context": "vim_mode == insert", "bindings": {"q w": "vim::NormalBefore"}}]"#);
    assert_eq!(
        home.load(),
        [
            ("jk".into(), ms(1000), ".vimrc".into()),
            ("jj".into(), ms(300), ".config/nvim/lua/config/keys.lua".into()),
            ("kj".into(), ms(300), ".config/nvim/lua/notes/init.lua".into()),
            ("jl".into(), ms(1000), "Pile/.obsidian.vimrc".into()),
            ("qq".into(), ms(1000), "Library/Application Support/Code/User/settings.json".into()),
            ("qw".into(), ms(1000), ".config/zed/keymap.json".into()),
        ]
    );
    let config = Config::load(&home.places());
    assert!(config.files.iter().any(|f| f.ends_with("lua/notes/init.lua")), "{:?}", config.files);
}

#[test]
fn sourced_files_are_followed() {
    let home = Home::new();
    home.write(".vimrc", "source ~/.vimrc.local\nso extra.vim\n").write("extra.vim", "set tm=900\ninoremap jk <Esc>\n");
    // `~` is the home in `Places`; a relative path is the file's own folder.
    assert_eq!(home.load(), [("jk".into(), ms(900), "extra.vim".into())]);
    let config = Config::load(&home.places());
    assert!(config.files.contains(&home.dir.path().join("extra.vim")), "{:?}", config.files);
}

/// A file a `source` or `require` names is watched whether it's there or not, so one deleted and
/// made again, or made for the first time, is read.
#[test]
fn named_files_are_watched_there_or_not() {
    let home = Home::new();
    home.write(".vimrc", "source ~/.vimrc.local\n").write(".config/nvim/init.lua", "require('keys')\n");
    let root = home.dir.path();
    let watched = [
        root.join(".vimrc.local"),
        root.join(".config/nvim/lua/keys.lua"),
        root.join(".config/nvim/lua/keys/init.lua"),
    ];
    let watches_all = |config: &Config| watched.iter().all(|p| config.files.contains(p));
    let config = Config::load(&home.places());
    assert!(watches_all(&config), "{:?}", config.files);
    assert_eq!(config.escapes, []);

    home.write(".vimrc.local", "inoremap jk <Esc>\n").write(".config/nvim/lua/keys/init.lua", "vim.keymap.set('i', 'jj', '<Esc>')\n");
    let config = Config::load(&home.places());
    assert!(watches_all(&config), "{:?}", config.files);
    assert_eq!(home.load(), [("jk".into(), ms(1000), ".vimrc.local".into()), ("jj".into(), ms(1000), ".config/nvim/lua/keys/init.lua".into())]);

    // Deleted, still watched; made again, read again.
    fs::remove_file(root.join(".vimrc.local")).unwrap();
    let config = Config::load(&home.places());
    assert!(watches_all(&config), "{:?}", config.files);
    assert_eq!(config.escapes.len(), 1);
    home.write(".vimrc.local", "inoremap kj <Esc>\n");
    assert_eq!(home.load()[0], ("kj".into(), ms(1000), ".vimrc.local".into()));
}

#[test]
fn lazyvim_waits_300_ms_and_its_config_files_count() {
    let home = Home::new();
    home.write(".config/nvim/init.lua", "require('config.lazy')\n")
        .write(".config/nvim/lazyvim.json", "{}")
        .write(".config/nvim/lua/config/lazy.lua", "require('lazy').setup({ spec = {} })\n")
        .write(".config/nvim/lua/config/keymaps.lua", "local map = vim.keymap.set\nmap('i', 'jk', '<esc>')\n");
    assert_eq!(home.load(), [("jk".into(), ms(300), ".config/nvim/lua/config/keymaps.lua".into())]);
    home.write(".config/nvim/lua/config/options.lua", "vim.opt.timeoutlen = 1200\n");
    assert_eq!(home.load(), [("jk".into(), ms(1200), ".config/nvim/lua/config/keymaps.lua".into())]);
}

#[test]
fn one_sequence_from_two_editors_waits_as_long_as_the_more_patient() {
    let home = Home::new();
    home.write(".vimrc", "inoremap jk <Esc>\n").write(".ideavimrc", "set timeoutlen=2000\ninoremap jk <Esc>\n");
    assert_eq!(home.load(), [("jk".into(), ms(2000), ".vimrc".into())]);
    home.write(".config/nvim/init.vim", "set notimeout\ninoremap jk <Esc>\n");
    assert_eq!(home.load(), [("jk".into(), None, ".vimrc".into())]);
    // Another editor's mapping of the same keys to something else takes nothing away.
    let home = Home::new();
    home.write(".vimrc", "inoremap jk <Esc>\n").write(".ideavimrc", "inoremap jk <C-o>\n");
    assert_eq!(home.load(), [("jk".into(), ms(1000), ".vimrc".into())]);
}

#[test]
fn candidates_name_every_file_that_could_appear() {
    let home = Home::new();
    let candidates = home.places().candidates();
    for file in [".vimrc", ".config/nvim/init.lua", ".config/nvim/lazyvim.json", ".ideavimrc", "Pile/.obsidian.vimrc", ".config/zed/keymap.json"] {
        assert!(candidates.contains(&home.dir.path().join(file)), "{file}");
    }
}

/// `hlsearch` and `incsearch` as `text` sets them: `None` where it says nothing.
fn search_options(syntax: Syntax, text: &str) -> (Option<bool>, Option<bool>) {
    let config = Config::parse(syntax, text, Path::new("/fixture"));
    (config.hlsearch, config.incsearch)
}

#[test]
fn vimscript_search_options_in_their_forms() {
    assert_eq!(search_options(Syntax::Vimscript, "set number\n"), (None, None), "nothing said");
    assert_eq!(search_options(Syntax::Vimscript, "set hlsearch\nset incsearch\n"), (Some(true), Some(true)));
    assert_eq!(search_options(Syntax::Vimscript, "set nohlsearch noincsearch\n"), (Some(false), Some(false)));
    assert_eq!(search_options(Syntax::Vimscript, "se hls is"), (Some(true), Some(true)), "short names");
    assert_eq!(search_options(Syntax::Vimscript, "set nohls nois"), (Some(false), Some(false)));
    assert_eq!(search_options(Syntax::Vimscript, "set hlsearch\nset nohlsearch\n"), (Some(false), None), "the last word wins");
    assert_eq!(search_options(Syntax::Vimscript, "set invhlsearch"), (Some(!HLSEARCH), None), "the other way from pile's default");
    assert_eq!(search_options(Syntax::Vimscript, "set nohls\nset hls!"), (Some(true), None));
    assert_eq!(search_options(Syntax::Vimscript, "set nu hls | set tm=500 nois \" comment hls"), (Some(true), Some(false)));
    assert_eq!(search_options(Syntax::Vimscript, "lua vim.opt.hlsearch = false"), (Some(false), None), "Lua in a vimrc");
    // The timeout beside them still counts.
    let config = Config::parse(Syntax::Vimscript, "set hls tm=500\ninoremap jk <Esc>", Path::new("/fixture"));
    assert_eq!(config.escapes[0].timeout, ms(500));
}

#[test]
fn lua_vscode_and_zed_search_options() {
    assert_eq!(search_options(Syntax::Lua, "vim.opt.hlsearch = false\nvim.o.incsearch = true"), (Some(false), Some(true)));
    assert_eq!(search_options(Syntax::Lua, "local opt = vim.opt\nopt.hlsearch = true\nopt.is = false"), (Some(true), Some(false)));
    assert_eq!(search_options(Syntax::Lua, "vim.cmd('set nohlsearch')"), (Some(false), None));
    assert_eq!(search_options(Syntax::Lua, "vim.opt.hlsearch = os.getenv('X')"), (None, None), "not a constant");
    assert_eq!(search_options(Syntax::VsCode, r#"{"vim.hlsearch": true, "vim.incsearch": false}"#), (Some(true), Some(false)));
    assert_eq!(search_options(Syntax::VsCode, r#"{"vim.hlsearch": "yes"}"#), (None, None));
    assert_eq!(search_options(Syntax::Zed, "[]"), (None, None), "Zed has no such options");
}

#[test]
fn search_options_default_on_and_on_wins_between_editors() {
    let home = Home::new();
    let config = Config::load(&home.places());
    assert_eq!((config.hlsearch(), config.incsearch()), (HLSEARCH, INCSEARCH));
    const { assert!(HLSEARCH && INCSEARCH, "with nothing said, pile highlights as ⌘F does") };
    home.write(".vimrc", "set nohlsearch\n");
    let config = Config::load(&home.places());
    assert_eq!((config.hlsearch(), config.incsearch()), (false, INCSEARCH), "a vimrc turns it off");
    home.write(".config/nvim/init.lua", "vim.opt.hlsearch = true\n");
    assert!(Config::load(&home.places()).hlsearch(), "Neovim's on wins over Vim's off");
}
