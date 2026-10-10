# never-panic probes (2026-10-10)

Evidence for `docs/PLAN-editor.md` D23.

- `src/main.rs`: 30 inputs (known crashers, deep nesting, long repetitions) run in child processes against
  pulldown-cmark 0.13.4 and upstream `main` at 953e44a, reporting panic, stack overflow, timeout or time.
  `cargo run --release`.
- `fuzz_targets/`: libFuzzer targets over `into_offset_iter`, asserting ranges are in bounds and on char
  boundaries. `fuzz.Cargo.toml` is their manifest (rename to `Cargo.toml` in its own directory). Build with
  `cargo +nightly fuzz build --fuzz-dir . -O -s none` (ASan builds hang at startup on macOS 27).

Results (2026-10-10, M4, `-s none`, seeded with ~600 of Sahil's markdown files):

- 0.13.4, pile's options rotated with all and none, one worker: #1129 rediscovered after ~3.5 min (4.1M inputs).
- `main` at 953e44a, six workers, 25 min, 42.1M inputs: no failure with pile's options or none; 2,737 with every
  option on, all from the unreleased `:::` container extension returning a range past the text's end
  (`:::s` → `ContainerBlock` 0..5 on 4 bytes).
