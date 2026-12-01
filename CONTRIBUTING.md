# Contributing

Issues are welcome: bugs, rough edges, ideas. For a bug, say what you did, what happened and what you expected,
with the commit or release you ran. A security problem goes privately instead
(`SECURITY.md`).

For a change bigger than a small fix, open an issue first so we can agree on the shape before you write it.

## Build and check

pile builds on macOS with Rust 1.98+ and Xcode 27 with the Metal toolchain (`xcodebuild -downloadComponent
MetalToolchain`); the README has the rest (iOS, scratch piles); `pile manual` lists every command.

```sh
PILE_DIR=/tmp/pile-try cargo run -p pile         # run it on a scratch pile
cargo test -p <crate>                            # the tests of the crates you changed
cargo test --workspace                           # everything, including whole user flows through the real window
cargo deny check licenses                        # new dependencies must be under a licence deny.toml allows
scripts/notices.sh                               # the third-party notices pile.app ships
```

Some changes have their own checks: `scripts/check-specs.sh` (the Quint specs), `scripts/check-verus.sh` (Verus
proofs), `scripts/check-shuttle.sh` (the writer's threads), `scripts/bench.sh` (performance budgets).

## Licence

pile is licensed under Apache-2.0. A contribution you submit is licensed under Apache-2.0 too (its section 5);
there's no CLA to sign.
