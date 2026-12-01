# shellcheck shell=bash
# Shared by pile's release scripts: `source scripts/lib.sh` from the repo root.

# The release's files as `<key in latest.json>=<file name>`, in the order latest.json lists them.
# Only what the release builds today (macOS); a platform's rows come with its build.
# shellcheck disable=SC2034 # used by the scripts that source this file
release_assets=(
  macos-universal=pile-macos-universal.app.tar.gz
  macos-universal-dmg=pile-macos-universal.dmg
)

# Prints the script's name and a message on stderr, and exits.
die() {
  echo "$(basename "$0"): $*" >&2
  exit 1
}

# The version in Cargo.toml's [workspace.package]: the app's version and the release tag without its `v`.
pile_version() {
  awk -F'"' '/^\[workspace\.package\]/ { s = 1; next } /^\[/ { s = 0 } s && /^version *=/ { print $2; exit }' Cargo.toml
}

# Whether $1 is a version pile.quest serves (its Worker's pattern): x.y.z, or x.y.z-pre.release.
is_version() {
  [[ $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]
}

# sha256 of a file, hex.
sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# The minisign public key installed piles check updates against: PUBLIC_KEY in crates/pile-update, so a
# release signed with any other key fails here rather than in everyone's pile. $PILE_MINISIGN_PUBLIC_KEY
# stands in for it, to try the scripts with a throwaway key.
release_public_key() {
  if [[ -n ${PILE_MINISIGN_PUBLIC_KEY:-} ]]; then
    echo "$PILE_MINISIGN_PUBLIC_KEY"
    return
  fi
  local key
  key=$(sed -nE 's/.*PUBLIC_KEY: *&str *= *"([A-Za-z0-9+\/=]+)".*/\1/p' crates/pile-update/src/lib.rs 2>/dev/null | head -1)
  [[ -n $key ]] || die "no PUBLIC_KEY in crates/pile-update/src/lib.rs (or set PILE_MINISIGN_PUBLIC_KEY)"
  echo "$key"
}

# minisign_check <public key> <file> <signature file> <trusted comment>: the signature is by that key, prehashed
# (pile-update checks a download as it streams in, which only a prehashed signature allows), and its trusted
# comment is exactly the one given (what ties a signature to its version and file name).
minisign_check() {
  local out comment
  out=$(minisign -V -H -P "$1" -m "$2" -x "$3") || die "$2: the signature doesn't verify"
  comment=$(sed -n 's/^Trusted comment: //p' <<<"$out")
  [[ $comment == "$4" ]] || die "$2: the signature says \"$comment\", not \"$4\""
}
