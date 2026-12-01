#!/usr/bin/env bash
# Checks an uploaded release as people will get it, through pile.quest, before latest.json points at it:
# every asset at https://pile.quest/download/<version>/<asset> has latest.json's size and sha256, its .minisig
# there is latest.json's signature, and that verifies against the key pile-update carries with the trusted
# comment "pile <version> <asset>"; SHA256SUMS lists the same sha256s, and its signature verifies too.
#
#   scripts/verify-published.sh <version> [dir]     dir holds the release's latest.json (default target/dist)
#
# PILE_DOWNLOAD_ORIGIN checks another site than https://pile.quest. Needs curl, jq and minisign.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
version=${1:?usage: scripts/verify-published.sh <version> [dir]}
dir=${2:-target/dist}
origin=${PILE_DOWNLOAD_ORIGIN:-https://pile.quest}
manifest=$dir/latest.json
[[ -f $manifest && $(jq -r .version "$manifest") == "$version" ]] || die "$manifest isn't $version's"
public_key=$(release_public_key)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# fetch <name> <file>: /download/<version>/<name> from the site; fails if it answers 404.
fetch() {
  local status
  status=$(curl --silent --show-error --retry 3 --output "$2" --write-out '%{http_code}' "$origin/download/$version/$1")
  case $status in
    200) ;;
    404)
      rm -f "$2"
      return 1
      ;;
    *) die "$origin/download/$version/$1: HTTP $status" ;;
  esac
}

for id in $(jq -r '.assets | keys[]' "$manifest"); do
  name=$(jq -r --arg id "$id" '.assets[$id].name' "$manifest")
  f=$tmp/$name
  fetch "$name" "$f" || die "$origin/download/$version/$name: not found"
  size=$(wc -c <"$f" | tr -d ' ')
  [[ $size == "$(jq -r --arg id "$id" '.assets[$id].size' "$manifest")" ]] || die "$name: $size bytes, not latest.json's"
  [[ $(sha256 "$f") == "$(jq -r --arg id "$id" '.assets[$id].sha256' "$manifest")" ]] || die "$name: not latest.json's sha256"
  fetch "$name.minisig" "$f.minisig" || die "$origin/download/$version/$name.minisig: not found"
  jq -j --arg id "$id" '.assets[$id].signature' "$manifest" | cmp -s - "$f.minisig" ||
    die "$name.minisig isn't latest.json's signature"
  minisign_check "$public_key" "$f" "$f.minisig" "pile $version $name"
  echo "ok $origin/download/$version/$name ($size bytes)"
done

fetch SHA256SUMS "$tmp/SHA256SUMS" || die "$origin/download/$version/SHA256SUMS: not found"
for id in $(jq -r '.assets | keys[]' "$manifest"); do
  line=$(jq -r --arg id "$id" '.assets[$id] | "\(.sha256)  \(.name)"' "$manifest")
  grep -qxF "$line" "$tmp/SHA256SUMS" || die "SHA256SUMS hasn't \"$line\""
done
if fetch SHA256SUMS.minisig "$tmp/SHA256SUMS.minisig"; then
  minisign_check "$public_key" "$tmp/SHA256SUMS" "$tmp/SHA256SUMS.minisig" "pile $version SHA256SUMS"
  echo "ok $origin/download/$version/SHA256SUMS and its signature"
else
  # The site doesn't serve it yet (its Worker routes SHA256SUMS.minisig from the next deploy on): check the
  # one made here instead.
  echo "$(basename "$0"): $origin/download/$version/SHA256SUMS.minisig: not found; checked $dir's copy" >&2
  minisign_check "$public_key" "$tmp/SHA256SUMS" "$dir/SHA256SUMS.minisig" "pile $version SHA256SUMS"
  echo "ok $origin/download/$version/SHA256SUMS"
fi
