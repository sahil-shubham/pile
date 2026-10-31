#!/usr/bin/env bash
# Every Verus proof in pile's crates, checked (specs/README.md, Verus): the prover installed if
# it's missing (pinned: the Verus release and the Rust it needs, under ~/.cache/pile-formal/verus),
# then `cargo verus verify` for each crate with `verus!` blocks, which must prove all of them, and
# each injected bug (`--cfg verus_bug_*`, declared in the crate's `check-cfg`), which must make a
# proof fail. A normal `cargo build` erases the proofs (vstd), for every target, wasm32 included.
#
#   scripts/check-verus.sh               everything
#   scripts/check-verus.sh <regex>       only the checks whose names match
#
# Progress on stderr; the summary on stdout, one line per check, in check-specs.sh's format
# (which runs this as its last section). Exit 1 if anything didn't go as it must.
# Logs: target/verus/logs/<check>.log; the build in target/verus (its own Rust, so its own folder).
set -uo pipefail
{

ROOT=$(cd "$(dirname "$0")/.." && pwd)
FORMAL=${PILE_FORMAL:-$HOME/.cache/pile-formal}

# The crates whose `verus!` blocks are proved, dependencies first.
CRATES=(pile-protocol pile-server pile-merge pile-core)
# crate:cfg, each a bug that must make a proof fail.
BUGS=(
  pile-protocol:verus_bug_names_dot_part
  pile-protocol:verus_bug_hex_low_first
  pile-protocol:verus_bug_request_space
  pile-protocol:verus_bug_invite_max_server
  pile-protocol:verus_bug_replay_floor_stays
  pile-protocol:verus_bug_resume_keeps_earlier
  pile-server:verus_bug_gateway_removes_chunks
  pile-server:verus_bug_registry_any_bound
  pile-server:verus_bug_window_takes_manifests
  pile-server:verus_bug_public_reads_manifest
  pile-server:verus_bug_look_overflows
  pile-server:verus_bug_not_modified_while_pending
  pile-server:verus_bug_removed_keeps_prefix
  pile-merge:verus_bug_split_origin
  pile-core:verus_bug_scan_next_at_newline
  pile-core:verus_bug_cut_at_good_len
  pile-core:verus_bug_append_keeps_torn
  pile-core:verus_bug_save_rename_first
  pile-core:verus_bug_save_ack_early
)

# Verus moves weekly and its syntax with it: bump on purpose, with vstd's pin in the crates'
# Cargo.toml (`--check-toolchain` below says if the two drift apart).
VERUS_VERSION=0.2026.10.26.d17fbd0
RUST_VERSION=1.99.1

FILTER=""
for arg in "$@"; do
  case $arg in
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    -*) echo "unknown option $arg" >&2; exit 2 ;;
    *) FILTER=$arg ;;
  esac
done

say() { printf '%s\n' "$*" >&2; }
die() { say "check-verus: $*"; exit 1; }
now() { perl -MTime::HiRes=time -e 'printf "%.3f", time'; }
sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }

# --- The prover ------------------------------------------------------------------------------

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) PLATFORM=arm64-macos; VERUS_SHA256=5e62be446a5da782d64caeee41bb1490c8aa3c65c0afe380d1c1dcbe207571ff ;;
  Darwin-x86_64) PLATFORM=x86-macos; VERUS_SHA256=24a23b0267f7a225c6ece4bc019930ca273bd57207fe0c1dd3cc7dc5726a37bc ;;
  Linux-x86_64) PLATFORM=x86-linux; VERUS_SHA256=361674d05f0c1b2c9c3f4d5bc56a8fb2ab9241ed0cceca27780668c292bb4940 ;;
  Linux-aarch64) PLATFORM=arm64-linux; VERUS_SHA256=55d0179000c2c78732825d47a8b8fed1aa4afbe6d24896acc6e060eddcd338e4 ;;
  *) die "no pinned Verus for $(uname -s) $(uname -m)" ;;
esac

VERUS_HOME=$FORMAL/verus
VERUS_DIR=$VERUS_HOME/verus-$PLATFORM
# Verus's Rust, apart from the one pile builds with (~/.rustup untouched).
export RUSTUP_HOME=$VERUS_HOME/rustup
export PATH=$VERUS_DIR:$PATH
unset RUSTUP_TOOLCHAIN

installed_version() {
  [[ -f $VERUS_DIR/version.json ]] && perl -ne 'print $1 if /"version"\s*:\s*"([^"]+)"/' "$VERUS_DIR/version.json"
}

install_verus() {
  [[ $(installed_version) == "$VERUS_VERSION" && -x $VERUS_DIR/cargo-verus ]] && return
  say "installing Verus $VERUS_VERSION into $VERUS_DIR"
  mkdir -p "$VERUS_HOME"
  local zip=$VERUS_HOME/verus.zip
  local url="https://github.com/verus-lang/verus/releases/download/release/$VERUS_VERSION/verus-$VERUS_VERSION-$PLATFORM.zip"
  say "  downloading $url"
  curl -fsSL --retry 3 -o "$zip" "$url" || die "download failed: $url"
  [[ $(sha256 "$zip") == "$VERUS_SHA256" ]] || { rm -f "$zip"; die "checksum mismatch: $url"; }
  rm -rf "$VERUS_DIR"
  (cd "$VERUS_HOME" && unzip -q "$zip") && rm -f "$zip"
  [[ $(installed_version) == "$VERUS_VERSION" ]] || die "Verus $VERUS_VERSION isn't at $VERUS_DIR"
}

install_rust() {
  command -v rustup >/dev/null || die "rustup is needed for Verus's Rust $RUST_VERSION: https://rustup.rs"
  rustup toolchain list 2>/dev/null | grep -q "^$RUST_VERSION-" && return
  say "installing Rust $RUST_VERSION (minimal) into $RUSTUP_HOME"
  rustup toolchain install "$RUST_VERSION" --profile minimal >&2 || die "rustup couldn't install $RUST_VERSION"
}

# Nothing selected: nothing to install.
any=0
for check in "${CRATES[@]}" "${BUGS[@]}"; do
  [[ -z $FILTER || "verus $check" =~ $FILTER ]] && any=1
done
(( any )) || exit 0

install_verus
install_rust
export RUSTUP_TOOLCHAIN=$RUST_VERSION

OUT=$ROOT/target/verus
LOGS=$OUT/logs
mkdir -p "$LOGS"
export CARGO_TARGET_DIR=$OUT

# --- The checks ------------------------------------------------------------------------------

SUMMARY=()
FAILED=0

selected() { [[ -z $FILTER || $1 =~ $FILTER ]]; }

record() {
  local name=$1 want=$2 got=$3 secs=$4 note=$5
  local mark=PASS
  if [[ $got != "$want" ]]; then mark=FAIL; FAILED=1; fi
  SUMMARY+=("$(printf '%-4s  %-52s  want %-9s got %-9s %7ss  %s' "$mark" "$name" "$want" "$got" "$secs" "$note")")
  say "$(printf '%-4s %s (%ss, %s)' "$mark" "$name" "$secs" "$got")"
}

# verify <name> <want: ok | violation> <crate> [cfg]: the crate's proofs, from a clean build of
# it (cargo doesn't count a `--cfg` given to Verus in what it rebuilds for), with the bug's cfg
# given to that crate alone. ok: everything proved; violation: proofs ran and one failed (a
# build error is neither).
verify() {
  local name=$1 want=$2 crate=$3 cfg=${4:-}
  selected "$name" || return 0
  local log=$LOGS/${name// /-}.log start code
  start=$(now)
  local args=(verify -p "$crate" --check-toolchain)
  [[ -n $cfg ]] && args+=(--fwd-verus-args-to roots)
  args+=(-- --triggers-mode silent)
  [[ -n $cfg ]] && args+=(--cfg "$cfg")
  {
    (cd "$ROOT" && cargo clean -p "$crate") &&
      (cd "$ROOT" && cargo-verus "${args[@]}")
  } >"$log" 2>&1
  code=$?
  local secs results got
  secs=$(perl -e "printf '%.1f', $(now) - $start")
  # The crate's own line is the last: dependencies verified first.
  results=$(grep -Eo 'verification results:: [0-9]+ verified, [0-9]+ errors?' "$log" | tail -1)
  if [[ -z $results ]]; then got=error
  elif (( code == 0 )) && [[ $results =~ ", 0 errors" ]]; then got=ok
  elif (( code != 0 )) && ! [[ $results =~ ", 0 errors" ]]; then got=violation
  else got=error
  fi
  record "$name" "$want" "$got" "$secs" "${results#verification results:: }"
}

START=$(now)
for crate in "${CRATES[@]}"; do
  verify "verus $crate" ok "$crate"
done
for bug in "${BUGS[@]}"; do
  verify "verus $bug" violation "${bug%%:*}" "${bug#*:}"
done

TOTAL=$(perl -e "printf '%.0f', $(now) - $START")
if (( ${#SUMMARY[@]} )); then
  say ""
  say "check-verus: $(printf '%s\n' "${SUMMARY[@]}" | grep -c '^PASS') passed, $(printf '%s\n' "${SUMMARY[@]}" | grep -c '^FAIL') failed, ${TOTAL}s (logs: target/verus/logs)"
  printf '%s\n' "${SUMMARY[@]}"
fi
exit $FAILED
}
