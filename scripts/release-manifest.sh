#!/usr/bin/env bash
# Signs a release and writes its manifest, in the folder holding its files (default target/dist):
#   <asset>.minisig   minisign signature, trusted comment "pile <version> <asset>"
#   SHA256SUMS        sha256 of every asset, and SHA256SUMS.minisig
#   latest.json       version, date, notes and, per asset, its name, sha256, size and signature: what the
#                     in-app updater (crates/pile-update) and pile.quest read
#
#   scripts/release-manifest.sh <version> [dir]
#
# The assets are scripts/lib.sh's release_assets, and each must be there. The app in the update must say
# it is <version>: a pile offered an update that turned out to be itself would take it again and again.
#
# The minisign secret key, unencrypted (`minisign -G -W`): $PILE_MINISIGN_KEY, the key file's path or its
# contents (CI), else ~/.config/pile/minisign.key. Every signature is checked against the public key
# crates/pile-update carries, so a release signed with any other key stops here, before it's uploaded.
# Needs minisign and jq. The notes come from scripts/release-notes.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
version=${1:?usage: scripts/release-manifest.sh <version> [dir]}
dir=${2:-target/dist}
is_version "$version" || die "not a version: $version"
public_key=$(release_public_key)

# What an earlier run wrote goes first, so a run that fails leaves no latest.json for publish-r2.sh to take.
rm -f "$dir/latest.json" "$dir/SHA256SUMS" "$dir/SHA256SUMS.minisig"
for entry in "${release_assets[@]}"; do
  [[ -f $dir/${entry#*=} ]] || die "no $dir/${entry#*=}"
  rm -f "$dir/${entry#*=}.minisig"
done

# The version the updater's pile.app says it is (CFBundleShortVersionString in its Info.plist).
app_version=$(tar -xzOf "$dir/pile-macos-universal.app.tar.gz" pile.app/Contents/Info.plist |
  awk '/<key>CFBundleShortVersionString<\/key>/ { next_one = 1; next }
    next_one && !found { gsub(/.*<string>|<\/string>.*/, ""); found = $0 } END { print found }')
[[ $app_version == "$version" ]] || die "the pile.app in pile-macos-universal.app.tar.gz is $app_version, not $version"

if [[ -z ${PILE_MINISIGN_KEY:-} ]]; then
  key=$HOME/.config/pile/minisign.key
  [[ -f $key ]] || die "no minisign key: set PILE_MINISIGN_KEY, or put the key in $key"
elif [[ -f $PILE_MINISIGN_KEY ]]; then
  key=$PILE_MINISIGN_KEY
else
  # The key's contents, from a CI secret.
  key=$(mktemp)
  trap 'rm -f "$key"' EXIT
  printf '%s\n' "$PILE_MINISIGN_KEY" >"$key"
fi

# sign <file>: <file>.minisig, then checks it as pile will.
sign() {
  local comment
  comment="pile $version $(basename "$1")"
  rm -f "$1.minisig"
  # No terminal to ask for a password on: an encrypted key fails rather than waits.
  minisign -S -s "$key" -m "$1" -x "$1.minisig" -t "$comment" </dev/null >/dev/null
  minisign_check "$public_key" "$1" "$1.minisig" "$comment"
}

sums=$dir/SHA256SUMS
: >"$sums"
assets='{}'
for entry in "${release_assets[@]}"; do
  id=${entry%%=*} name=${entry#*=}
  f=$dir/$name
  hash=$(sha256 "$f")
  printf '%s  %s\n' "$hash" "$name" >>"$sums"
  sign "$f"
  assets=$(jq --arg id "$id" --arg name "$name" --arg sha "$hash" --argjson size "$(wc -c <"$f" | tr -d ' ')" \
    --rawfile sig "$f.minisig" '.[$id] = {name: $name, sha256: $sha, size: $size, signature: $sig}' <<<"$assets")
done
sign "$sums"

notes=$(scripts/release-notes.sh "$version")
[[ -n $notes ]] || echo "$(basename "$0"): no notes for $version in CHANGELOG.md or a tag v$version" >&2
jq -n --arg version "$version" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --arg notes "$notes" --argjson assets "$assets" \
  '{version: $version, date: $date, notes: (if $notes == "" then null else $notes end), assets: $assets}' >"$dir/latest.json.part"
mv "$dir/latest.json.part" "$dir/latest.json"
echo "$dir/latest.json"
