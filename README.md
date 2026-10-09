# pile

A keyboard-first place to write, with an agent you talk to beside your writing, never inside it.

Open pile and today's page is under the caret. There's no save, no titles, no folders to choose: the page saves
itself, every change goes through a write-ahead edit log first. Select a passage and press ⌘L to ask about it: the
answer streams into a thread beside the page. The agent can read your pile but not change it; the one thing it
writes is `agent/feedback.md`, when you tell it something about pile itself.

Native macOS app in Rust on [GPUI](https://www.gpui.rs) via [gpui-kit](https://gpui-kit.com) (base layer only).

## Build and run

Needs Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`). The
build uses Xcode even if `xcode-select` points at the Command Line Tools (`.cargo/config.toml`).

```sh
scripts/bundle.sh --install                   # build, sign and install /Applications/pile.app
cargo run -p pile --release                   # or run it from here; writes to ~/Pile
PILE_DIR=/tmp/pile-try cargo run -p pile      # a scratch pile
cargo test --workspace                        # unit tests + whole user flows through the real window
scripts/bench.sh --launch                     # perf against bench/budgets.json (opens pile.app 22 times)
```

The first ⌘L asks for a model: OpenRouter (requests only go to providers that keep nothing), a model on this Mac
(Ollama `http://localhost:11434/v1`, LM Studio `http://localhost:1234/v1`) or any OpenAI-compatible endpoint. The
key goes to the keychain. ⌘↩ sends, ⌘. stops, Esc goes back to the page, ⌘J shows or hides the thread.

Any markdown or text file opens in pile: Finder's Open With, a drop on the Dock icon, ⌘O, or `pile path[:line]` in a
terminal (link it once: `ln -sf /Applications/pile.app/Contents/MacOS/pile ~/.local/bin/pile`). Files in `~/Pile`
open in place in the main window; anything else gets a window for its folder. ⌘P finds a file, ⌘⇧L shows the
folder and the outline, ⌘[ / ⌘] go back and forward, ⌥⌘[ / ⌥⌘] step through days.

`pile history <file> [--at 14:00 | --seq N]` rebuilds a page as it was; `pile perf` summarises launch and running
cost from the local perf log.

## Where things are

| Path | What |
|---|---|
| `crates/pile-core` | No GPUI: pages, atomic saves, the edit log, the writer thread, perf counters |
| `crates/pile-agent` | No GPUI: the agent loop, tools, endpoints and the privacy rule, thread files |
| `crates/pile` | The app: window, editor, markdown styling, the Ask panel, style system, perf probes |
| `vendor/` | gpui-kit and gpui-base with small patches (see `vendor/README.md`) |
| `docs/` | Plans, spikes and measurements, research (`docs/README.md`) |
