# pile

**Open it. Write.**

A Markdown editor that's ready before you are. Plain files on your disk, Vim keys if you want them, and sync
through storage you own.

![Today's page in pile: Markdown rendered as you type, the markers showing only where the caret is](docs/images/today.webp)

**[Download from pile.quest](https://pile.quest)** · macOS 14 or later, Apple silicon and Intel · a beta. The iPhone
app is in testing: email hello@sahil-shubham.in for access.

## Fast and small

pile's editor is its own, written in Rust on [GPUI](https://www.gpui.rs), the GPU UI framework Zed is built on.
Markdown renders as you type and the syntax only shows on the span your caret is in: headings, lists and tasks,
quotes, highlights, code with highlighting, tables you resize by dragging, math and images.

| On an M-series Mac, release build | |
|---|---|
| Click to typing, with a 616-day journal | about 0.25 s |
| A keystroke | on screen within the next frame |
| Memory at rest | about 40 MB, of which pile's own heap is about 3 MB |
| CPU while idle | 0.5 %: the caret doesn't blink |

Measured by `scripts/bench.sh` against `bench/budgets.json`.

## Vim, properly

pile → Vim Keys. Normal, Insert and Visual modes, counts, motions, operators with text objects, `.`, search and a
command line, with Space as a leader for pile's own commands. Your `jk` comes from your `.vimrc`, `init.lua`,
`.ideavimrc` or Zed keymap. A command pile doesn't have is refused by name, never run as stray letters, and every
change is an ordinary edit you can undo.

## Your own cloud

Sync runs on your Cloudflare account or any S3 bucket, never ours: pile sets up its small server there, and R2 is
free up to 10 GB. Everything is encrypted on the device before it leaves. Every device writes offline and their edits
merge with [Eg-walker](https://arxiv.org/abs/2409.14252), even on the same page. Share any page as a web page served
from that same server, and snapshot the whole pile to an external disk or a NAS (`pile backup`, `pile restore`).

## Plain files, every keystroke kept

```
~/Pile
├── days/2026-12-01.md      today's page, open when pile starts
├── notes/reading-list.md   ⌘N, or type [[ and a name
├── assets/                 images you paste or drop
└── .pile/                  the edit log, settings, history
```

Plain Markdown that Obsidian, VS Code, grep and git read as they are; pile never rewrites a byte you didn't touch.
There's no Save: every change reaches a checksummed log on disk before the file is replaced, atomically, on a thread
typing never waits for. A crash loses nothing you saw, a power cut at most the last two seconds. ⌘⇧H rewinds any
page to any moment, and `pile history <file> --at 14:00` does it from a terminal.

The save path is [modelled in Quint](specs/README.md) with a power cut between any two steps, replayed through the
real code on a simulated disk, and its core functions are proved with Verus (`docs/PLAN-guarantees.md`).

## Not yet

Windows and Linux builds, backlinks, export, diagrams and footnotes. Keep `~/Pile` out of iCloud Drive or Dropbox
for now: use pile's own sync or snapshots. Something wrong? Help → Send Feedback…

Every key, setting and command is in the manual pile generates for itself: Help → pile Manual, or `pile manual`.

## Build from source

Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
PILE_DIR=/tmp/pile-try cargo run -p pile --release   # a scratch pile, leaving ~/Pile alone
scripts/bundle.sh --install                          # build, sign and install /Applications/pile.app
cargo test -p <crate>                                # the tests of what you changed
scripts/ios.sh sim                                   # the iPhone app on a simulator (also: test, device, bench)
```

The iPhone build needs `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` and `brew install xcodegen`.
[CONTRIBUTING.md](CONTRIBUTING.md) has the checks, [docs/](docs/README.md) the plans and research behind each part,
and [docs/RELEASING.md](docs/RELEASING.md) how a release is cut.

| Crate | What |
|---|---|
| `pile-core` | Pages, the edit log, atomic saves, the writer thread, snapshots |
| `pile-markdown`, `pile-editor` | The parser and the live-rendering editor |
| `pile` | The app: windows, menus, history, search, settings, the manual |
| `pile-merge`, `pile-sync`, `pile-protocol` | Merging edits from other devices, sync, the encrypted formats |
| `pile-server`, `pile-server-worker`, `pile-share` | The sync server on Cloudflare Workers, public share pages |
| `pile-vim`, `pile-agent`, `pile-import`, `pile-update` | Vim keys, the agent, Obsidian import, the updater |
| `pile-specs` | Replays of the Quint models through the real code |
| `pile-ios` | The iPhone app (in testing) |

## Licence

[Apache License 2.0](LICENSE). `NOTICE` lists the software by others pile includes, and `pile.app` carries the full
third-party notices. The name pile, its icon and its Cloudflare OAuth client aren't covered by the licence: see
[TRADEMARKS.md](TRADEMARKS.md).
