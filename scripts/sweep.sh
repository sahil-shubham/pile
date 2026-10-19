#!/usr/bin/env bash
# Keeps target/ from growing without end. Every rebuild leaves the previous build of a crate beside
# the new one (another hash), so target/ only grows; this removes build files no build has used
# for a week, then the oldest until target/ is under 30 GB. The post-commit install runs it after
# each install (scripts/install-latest.sh); `scripts/sweep.sh --dry-run` says what it would take.
#
# Needs cargo-sweep (`cargo install cargo-sweep`); without it, it says so and does nothing.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! cargo sweep --version >/dev/null 2>&1; then
  echo "sweep: cargo-sweep isn't installed (cargo install cargo-sweep)" >&2
  exit 0
fi
dry=()
[[ ${1:-} == --dry-run ]] && dry=(--dry-run)

before=$(du -sk target 2>/dev/null | cut -f1)
cargo sweep "${dry[@]}" --time 7 . >/dev/null
cargo sweep "${dry[@]}" --maxsize 30GB . >/dev/null
after=$(du -sk target 2>/dev/null | cut -f1)
echo "sweep: target/ $(( before / 1048576 )) GB → $(( after / 1048576 )) GB"
