pile → Vim Keys turns Vim's keys on in the page, in every window; Settings → Editor has the same switch. pile's Vim has Normal, Insert, Visual and Visual Line modes, counts, motions, operators with text objects, `.`, search, a small command line, and Space as a leader for pile's own commands. Every change it makes is an ordinary edit, in the page's history and taken back with `u` or ⌘Z. Yanks and deletes go to the Mac's clipboard.

⎋ and ⌃[ leave Insert mode, and so does your own way out: an `inoremap jk <Esc>` (with its `timeoutlen`) in `~/.vimrc`, Neovim's `init.lua` or `init.vim`, `~/.ideavimrc`, the pile's `.obsidian.vimrc`, VS Code's `vim.insertModeKeyBindings` or Zed's keymap. pile reads them when Vim keys turn on, and again when those files change; it has no `jk` of its own.

A Vim command pile's Vim doesn't have is refused by name and does nothing, rather than running its letters as other commands; the list is at the end of this section. `:q!` says why there's nothing to throw away: pile keeps every keystroke.

New to Vim? openvim.com teaches the keys pile has.
