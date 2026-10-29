#!/usr/bin/env bash
# The editor ↔ writer channel's real threads under Shuttle's schedulers
# (crates/pile-core/tests/writer_shuttle.rs; the protocol is specs/writer.qnt). pile-core is built
# with `--cfg shuttle`, which swaps the writer's thread primitives for Shuttle's
# (crates/pile-core/src/sync.rs), into its own target folder so pile's builds are untouched.
#
#   scripts/check-shuttle.sh                 every test, ITERATIONS runs per scheduler (2000)
#   scripts/check-shuttle.sh <filter>        only the tests whose names match
#   PILE_SHUTTLE_ITERATIONS=20000 scripts/check-shuttle.sh
#   SHUTTLE_RANDOM_SEED=7 scripts/check-shuttle.sh     another seed
#
# A failure prints the schedule that reproduces it (`shuttle::replay`).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
export RUSTFLAGS="${RUSTFLAGS:-} --cfg shuttle"
export CARGO_TARGET_DIR="$ROOT/target/shuttle"
exec cargo test --release -p pile-core --features sim --test writer_shuttle -- --test-threads 1 "$@"
