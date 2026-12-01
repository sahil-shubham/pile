# pile

A keyboard-first place to write, with an agent you talk to beside your writing, never inside it.

Open pile and today's page is under the caret. There's no save, no titles, no folders to choose: the page saves
itself, every change goes through a write-ahead edit log first. Select a passage and press ⌘L to ask about it: the
answer streams into a thread beside the page. The agent can read your pile but not change it; the one thing it
writes is `agent/feedback.md`, when you tell it something about pile itself.

The first time, pile makes its folder, `~/Pile` (or the one `PILE_DIR` names), without asking, and today's page opens
with a welcome under its first line: what pile is, where the pages are (Show in Finder), the keys to get around, a
Vim keys switch and, once the pile syncs, its recovery kit. It goes at the first key and never comes back once
anything has been written. After that an empty day page shows a quiet hint (where it's saved, ⌘P, ⌘⇧L, ⌘L) until
each key it names has been used once. Settings → Pages shows the folder. Private Mode and the line's age ("You,
just now" after the caret's line when you pause) each say what they are the first time they show, and the sidebar
says what `agent/` is for.

Something wrong, or an idea? Help → Send Feedback… (Settings → Send Feedback… on the iPhone) writes Sahil an email
from your own mail; diagnostics are optional and shown in full first.

Native macOS app in Rust on [GPUI](https://www.gpui.rs) via [gpui-kit](https://gpui-kit.com) (base layer only).

## Build and run

Needs Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`). The
build uses Xcode even if `xcode-select` points at the Command Line Tools (`.cargo/config.toml`).

```sh
scripts/bundle.sh --install                   # build, sign and install /Applications/pile.app (restarting a running pile); links `pile` in ~/.local/bin
git config core.hooksPath .githooks           # once, on the maintainer's Mac: every commit, merge, rebase and branch switch reinstalls /Applications/pile.app in the background
cargo run -p pile --release                   # or run it from here; writes to ~/Pile
PILE_DIR=/tmp/pile-try cargo run -p pile      # a scratch pile
cargo test --workspace                        # unit tests + whole user flows through the real window
scripts/bench.sh --launch                     # perf against bench/budgets.json (opens pile.app 22 times)
scripts/ios.sh sim [--screenshot out.png]     # iOS: build crates/pile-ios and run it on an iPhone 17 simulator
scripts/ios.sh test                           # iOS: XCUITest on the simulator (typing, Return, the panel, the picker)
scripts/ios.sh device [--sync]                # iOS: on a paired iPhone (release; signed with the Xcode account); --sync joins this Mac's sync
scripts/ios.sh bench [N] [--pile DIR]         # iOS: perf on the iPhone against bench/budgets-ios.json (unlocked, Auto-Lock off)
pile sync connect | link | join | now | status | forget   # Settings' sync, from a terminal
```

iOS needs `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`, `brew install xcodegen` and, for `sim`,
the simulator runtime (`xcodebuild -downloadPlatform iOS`). The pile is in the app's Documents folder, which the
Files app shows. On the phone, swipe in from the left edge for the sidebar (files, outline, threads) and pull the
page down from its top for the picker.

With the hooks on, `scripts/install-latest.sh` rebuilds after git changes the code and installs without
interrupting you: a running pile keeps its build until you next open it. It builds the commit, not uncommitted
edits (in a checkout at `target/install-tree`, sharing `target/`); `scripts/bundle.sh --install` builds what's in
the working tree. `PILE_INSTALL_DRY=1 scripts/install-latest.sh` builds without installing. Builds log to
`target/install.log`.

Everything built from this repo goes to one `target/` (the vendored crates' own tests and pile-merge's fuzz and
wasm crates too), and debug builds keep only line tables for pile's code and no debug info for dependencies
(`.cargo/config.toml`; `CARGO_PROFILE_DEV_DEBUG=full` for a debugger). After each install, `scripts/sweep.sh`
removes build files unused for a week and keeps `target/` under 30 GB (needs `cargo install cargo-sweep`).

Settings: ⌘, on the Mac, Settings at the bottom of the panel on the iPhone. Sync & backup (`docs/PLAN-sync.md`):
every device writes offline and their writing merges. Signing in needs a Cloudflare account, which is free: your
notes go to R2, Cloudflare's storage, in your own account, free up to 10 GB, though turning R2 on asks for a card
(Settings says so beside the button). On the Mac, Sign in with Cloudflare makes the bucket and this
Mac's key; then Add a device… under Devices makes the other device a key of its own (Cloudflare asks in the browser
each time) and copies its link, which you paste into Settings there (Join from another device), once; Remove
deletes a device's key. Or make an R2 bucket and token in the dashboard and enter them under "Another S3 bucket…";
the other devices then paste that device's link (Copy link) and share its key. Everything is encrypted on the
device; the bucket, token and key live in each device's Keychain. pile syncs every 30 seconds while it's in front,
and when you switch to or away from it. Snapshots to a folder are a row in the same section (pile → Back Up Now
makes one at once). Settings → Editor → See the keys opens Help → Keyboard Shortcuts at what pile's Vim does.

The first ⌘↩ in a thread asks for an OpenRouter key (made at openrouter.ai/keys, a link in the setup; OpenRouter is
prepaid) and a model; requests only go to providers that keep nothing. The key goes to the keychain, one for all your
piles (a scratch pile named by `PILE_DIR` keeps its own, so trying pile never replaces yours). Esc leaves the setup
and the question stays in its note: connect later in Settings → Agent, then ⌘↩ in the note sends it. The setup and
Settings offer OpenRouter only; there's no model on this Mac in either. A server you run yourself, such as Ollama
(`http://localhost:11434/v1`) or LM Studio (`http://localhost:1234/v1`), needs no key: put its `base_url` and `model`
under `agent` in `.pile/settings.json`. pile can't tell where such a server sends your words (a proxy on this Mac
forwards them to the cloud). ⌘↩ sends, ⌘. stops, Esc goes back to the page.

Any markdown or text file opens in pile: Finder's Open With, a drop on the Dock icon, ⌘O, or `pile path[:line]` in a
terminal. `pile .` opens the current folder (only that window, if pile wasn't running), and a bare `pile` brings pile
forward; both hand off to the one running pile. Files in `~/Pile`
open in place in the main window; anything else gets a window for its folder. ⌘P (Vim: `Space Space`) finds a file,
⌘⇧F (Vim: `Space /`) searches the text of every file in the folder, ⌘⇧L shows the folder and the outline, ⌘[ / ⌘]
go back and forward (so do a mouse's back and forward buttons, and a swipe across the trackpad as System Settings
sets it, as in Safari), ⌥⌘[ / ⌥⌘] step through days. ⌘-click or ⌥↩ (Vim: `gd`) follows a link (a web address, bare
`https://…` too, opens in the browser); ⌘⇧-click or ⌥⇧↩ (Vim: `gD`), or ⌘↩ instead of ↩ in ⌘P / ⌘⇧F, opens it in a
new window. A file
is shown in one window at a time: opening it again brings that window forward.

Most commands are in the menu bar with their keys, and Help → Keyboard Shortcuts lists those and the page's own
(continuing and nesting lists); the formatting keys (⌘B, ⌘I, ⌘K for a link, ⌘1–⌘6 for headings) aren't in a menu yet.
Right-click opens pile's own menu for where you clicked: a link's commands, Cut / Copy / Paste, highlighting in five
colours (a row of dots; `==text==` for yellow, Obsidian's `<mark style>` for the rest), Ask About Selection and Page
History.

**Private mode** (View → Private Mode, ⌃⌘P), for showing pile to people or sharing a screenshot: every word on screen,
file names included, is shown as a made-up word of the same shape, and images as coarse mosaics, while everything
keeps working and the files, saves, copy, the agent and sync see the real text. The words come from a keyed
cryptographic hash with a random key made each time the mode is turned on and never saved, so a screenshot can't
be decoded; word lengths, capitals, punctuation and the page's structure still show. Day titles stay real dates.

⌘N (Vim: `Space n`) makes a note in `notes/` (or opens the one already called that), and ⌘P offers "New note …" when
nothing has the name you typed. File → Rename… renames the page in its folder, its history going with it (day pages
keep their date; links to the old name aren't rewritten), and File → Move to Trash puts it in the Trash. A copy made
in the Finder starts its own history and never touches the original's. ⌘= / ⌘- / ⌘0 make the page's text bigger,
smaller or its usual 16 px (12 to 28, saved as `editor.text_size`). After midnight, the main window moves on to the
new day's page at the first minute without typing, so a sentence isn't split across two days.

**History**: ⌘⇧H (Vim: `Space h`) lists the moments of the page shown, newest first: where writing paused, and every
change from outside pile or another device. ↓ previews the page as it was then; ↩ puts it back as one edit that ⌘Z
takes back. The notices after a crash or an outside change point here.

**Vim keys**: pile → Vim Keys (saved as `editor.vim` in `.pile/settings.json`). Normal, Insert, Visual and Visual
Line; counts, motions, `d c y > <` with motions and text objects, `.`, `/ ? n N * #`, `:w :q :wq :x :N`, `ZZ`, Tab and
⇧Tab on list items. Esc leaves Insert mode, and so do your own escapes: an `inoremap jk <Esc>` (and `timeoutlen`) in
`~/.vimrc`, Neovim's `init.lua`/`init.vim`, `~/.ideavimrc`, the pile's `.obsidian.vimrc`, VS Code's
`vim.insertModeKeyBindings` or Zed's keymap, read when Vim keys turn on and again when those files change; pile has no
`jk` of its own. Yanks go to the system clipboard. A Vim command pile lacks (registers, marks, macros, `gU`, `:s`, …)
is refused by name and does nothing; `:q!` says pile keeps every keystroke instead of closing. The full list is at
the top of `crates/pile-vim/src/lib.rs`.

**Snapshots**: pile → Backup Folder… picks a folder (an external disk, iCloud Drive, a NAS; saved as `backup.folder`
in `.pile/settings.json`) and pile backs up the whole pile there, `.pile/` included: 60 s after launch, every hour,
when the day changes and on quit, or now with pile → Back Up Now. Files are stored once by content and nothing in
the folder is ever rewritten, so sync services have nothing to conflict on. `pile snapshots` lists them,
`pile backup [--to DIR]` takes one, and `pile restore <name|latest> --to DIR [PATH...]` restores into a new folder,
checking every file against its hash (`--from DIR` reads another backup folder, for a pile that's gone).

`pile history <file> [--at 14:00 | --seq N]` rebuilds a page as it was; `pile perf` summarises launch and running
cost from the local perf log. `pile check [FOLDER] [--out FILE]` writes a fingerprint of the pile without writing
anything in it (every page's SHA-256, every history segment, what each history replays to and whether the page holds
it, the sync state), `pile check --bucket` lists the bucket, and `pile check --compare A B` says how two of either
differ (`docs/research/migration.md`).

## Where things are

| Path | What |
|---|---|
| `crates/pile-core` | No GPUI: pages, atomic saves, the edit log, the writer thread, perf counters |
| `crates/pile-agent` | No GPUI: the agent loop, tools, endpoints and the privacy rule, thread files |
| `crates/pile` | The app: window, editor, markdown styling, the Ask panel, style system, perf probes |
| `vendor/` | gpui-kit and gpui-base with small patches (see `vendor/README.md`) |
| `docs/` | Plans, spikes and measurements, research (`docs/README.md`) |

## Licence

pile is licensed under the [Apache License 2.0](LICENSE). `NOTICE` lists the software by others it includes, and
`pile.app` carries the full third-party notices (`scripts/notices.sh`). The name pile, its icon and its Cloudflare
OAuth client aren't covered by the licence: see [TRADEMARKS.md](TRADEMARKS.md).
