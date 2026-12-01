# pile

**Just write. It's already kept.**

pile is a Markdown editor for the notes you keep. It opens on today's page, in a folder of plain files, and takes
away the things you shouldn't have to think about while you write: where it goes, whether it's saved, and what
changed when.

![Today's page in pile: Markdown rendered as you type, the markers showing only where the caret is](docs/images/today.webp)

macOS 14 or later. A beta for friends: download it from [pile.quest](https://pile.quest).

## Where it goes

Nowhere you have to choose. pile makes one folder, `~/Pile`, and today's page is open when it starts:

```
~/Pile
├── days/2026-12-01.md      today, made with the first key you type
├── notes/reading-list.md   ⌘N, or type [[ and a name
├── assets/                 images you paste or drop
└── .pile/                  the edit log, settings, history
```

No titles to invent, no folder to pick, no "new note" ceremony. After midnight pile moves on to the new day at
your first pause, so a sentence never splits across two pages. ⌘P finds any file, ⌘⇧F searches the text of all of
them, and `[[` links a note with an ordinary Markdown link any other app can follow.

## Whether it's saved

There's no Save. Every change reaches an append-only, checksummed log on disk before the page's file is
replaced, and the file is replaced atomically (`F_FULLFSYNC`, then a rename) on a thread typing never waits for.

- If pile crashes or is killed, nothing you saw on screen is lost.
- If the power goes, at most the last flush window is lost (up to 2 s today).
- The file on disk never holds text the log can't reproduce, and never half of an old and a new version.

That isn't only tested, it's checked three ways (`specs/README.md`, `docs/PLAN-guarantees.md`):

1. **Modelled.** The save sequence is a [Quint](https://quint-lang.org) model with a power cut possible between any
   two steps, checked in every state. Each claim is paired with a deliberately broken order that must fail:
   logging after the swap, reporting "saved" too early, swapping in an unflushed file.
2. **Replayed on the real code.** The model's traces drive the real `Doc`, `Writer` and log on a simulated disk
   that loses whatever a real one may lose at a power cut. The editor ↔ writer threads run under
   [Shuttle](https://github.com/awslabs/shuttle)'s schedulers, 2,000 runs each.
3. **Proved.** The small functions that decide what is kept, such as reading a log up to a torn record and the order
   of a save, are proved with [Verus](https://github.com/verus-lang/verus) for every input. The proved function is
   the one that ships, and each proof has a planted bug that must break it.

## What changed, and when

Because every edit is in the log with its time, every page has its history to the keystroke. ⌘⇧H lists a page's
moments; ↓ shows the page as it was; ↩ puts it back as one edit you can undo. When you pause, the caret's line says
who last changed it and when.

![Page History: the moments of today's page, one previewed](docs/images/history.webp)

```sh
pile history days/2026-12-01.md            # every change, in order
pile history days/2026-12-01.md --at 14:00 # the page as it was at two
```

Changes made by other apps are noticed and merged in as edits of their own, never written over. pile never
rewrites a byte you didn't touch: line endings, encoding and permissions stay as they were.

## The editor

pile's editor is its own, written in Rust on [GPUI](https://www.gpui.rs). Markdown renders as you type, and the
syntax only shows on the span your caret is in.

![The same line twice: the bold markers showing at the caret, then hidden](docs/images/markers.webp)

Headings, emphasis, lists and tasks, quotes, highlights, code blocks with highlighting, tables you can resize by
dragging, math (KaTeX-compatible, offline) and inline images. Find and replace with regex, focus and typewriter
modes, a source view (⌘/), and Vim keys if you want them.

It's small and quick. On an M-series Mac, release build:

| | |
|---|---|
| Click to typing, 616-day journal | about 0.25 s |
| A keystroke | on screen within the next frame |
| Memory at rest | about 40 MB, of which pile's own heap is about 3 MB |
| CPU while idle | 0.5 %, since the caret doesn't blink |

Measured by `scripts/bench.sh` against `bench/budgets.json` (`docs/SPIKES.md`).

## Also

- **Sync**, if you want it, through a Cloudflare R2 or any S3 bucket you own. Everything is encrypted on the device
  before it leaves, and every device can write offline.
- **Snapshots** to any folder, an external disk or a NAS: content-addressed and write-once. `pile backup`,
  `pile restore`.
- **Obsidian import** copies a vault (never writing to it) and turns its daily notes into days.
- **Updates** come from pile.quest, once a day, and only install with a matching SHA-256 and signature.
- An **agent** you can ask about a passage, off until you give it a key. It can read your pile but never change it.

Everything pile does, with every key, setting and command, is in its manual: Help → pile Manual, or
`pile manual`. The manual is generated by pile itself, so it matches the build you run.

## What to expect

pile is young. Your writing is safe; the app has rough edges.

- Built and tested on Apple silicon. Windows and Linux aren't built yet.
- Not yet: backlinks, export, diagrams and footnotes.
- Keep `~/Pile` out of iCloud Drive or Dropbox for now. Use pile's own sync or snapshots.
- Something wrong? Help → Send Feedback… writes an email from your own mail app, with diagnostics only if you tick
  them, shown in full first.

## Build from source

Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
PILE_DIR=/tmp/pile-try cargo run -p pile --release   # a scratch pile, leaving ~/Pile alone
scripts/bundle.sh --install                          # build, sign and install /Applications/pile.app
cargo test -p <crate>                                # the tests of what you changed
scripts/ios.sh sim                                   # the iPhone app on a simulator (also: test, device, bench)
```

The iPhone build needs `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` and `brew install xcodegen`.
On the maintainer's Mac, `git config core.hooksPath .githooks` reinstalls `/Applications/pile.app` in the
background after every commit (`scripts/install-latest.sh`).

[CONTRIBUTING.md](CONTRIBUTING.md) has the checks; [docs/](docs/README.md) has the plans and research behind each
part, and [docs/RELEASING.md](docs/RELEASING.md) how a release is cut.

| Crate | What |
|---|---|
| `pile-core` | Pages, the edit log, atomic saves, the writer thread, snapshots |
| `pile-markdown`, `pile-editor` | The parser and the live-rendering editor |
| `pile` | The app: windows, menus, history, search, settings, the manual |
| `pile-merge`, `pile-sync`, `pile-protocol` | Merging edits from other devices, sync, the encrypted formats |
| `pile-server`, `pile-server-worker`, `pile-share` | The optional sync server on Cloudflare Workers, public share pages |
| `pile-vim`, `pile-agent`, `pile-import`, `pile-update` | Vim keys, the agent, Obsidian import, the updater |
| `pile-specs` | Replays of the Quint models through the real code |
| `pile-ios` | The iPhone app (in testing) |

## Licence

[Apache License 2.0](LICENSE). `NOTICE` lists the software by others pile includes, and `pile.app` carries the full
third-party notices. The name pile, its icon and its Cloudflare OAuth client aren't covered by the licence: see
[TRADEMARKS.md](TRADEMARKS.md).
