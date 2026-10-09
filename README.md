# pile

A keyboard-first place to write, with an agent you talk to beside your writing, never inside it.

Open pile and today's page is under the caret. There's no save, no titles, no folders to choose: the page saves
itself, every change goes through a write-ahead edit log first, and the agent (coming next) helps organise what
you wrote instead of making you do it.

Native macOS app in Rust on [GPUI](https://www.gpui.rs) via [gpui-kit](https://gpui-kit.com) (base layer only).

## Build and run

Needs Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`). The
build uses Xcode even if `xcode-select` points at the Command Line Tools (`.cargo/config.toml`).

```sh
cargo run -p pile --release                   # writes to ~/Pile
PILE_DIR=/tmp/pile-try cargo run -p pile      # a scratch pile
cargo test --workspace                        # unit tests + whole user flows through the real window
scripts/bench.sh --launch                     # perf against bench/budgets.json (opens windows)
```

`pile history <file> [--at 14:00 | --seq N]` rebuilds a page as it was; `pile perf` summarises launch and running
cost from the local perf log.

## Where things are

| Path | What |
|---|---|
| `crates/pile-core` | No GPUI: pages, atomic saves, the edit log, the writer thread, perf counters |
| `crates/pile` | The app: window, editor, markdown styling, style system, perf probes |
| `vendor/` | gpui-kit and gpui-base with small patches (see `vendor/README.md`) |
| `docs/` | Plans, spikes and measurements, research (`docs/README.md`) |
