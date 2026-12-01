#!/usr/bin/env bash
# Tags a release: dates its CHANGELOG.md section, commits that, and tags v<version>. Pushing the tag runs
# .github/workflows/release.yml, which builds, signs and publishes it (docs/RELEASING.md).
#
#   scripts/release.sh            the version Cargo.toml says
#   scripts/release.sh 0.1.0      the same, after checking that Cargo.toml says 0.1.0
#
# The version itself is changed beforehand, by an ordinary commit to Cargo.toml's [workspace.package] and
# Cargo.lock (`cargo update --workspace`): this changes no Rust. Write the release's notes under
# `## Unreleased` in CHANGELOG.md first; they become its `## <version> (<date>)` section, the tag's message
# and latest.json's notes (what pile shows when it offers the update). Needs a clean working tree.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh

version=$(pile_version)
if [[ -n ${1:-} && ${1#v} != "$version" ]]; then
  die "Cargo.toml's version is $version, not ${1#v}: change it there (and in Cargo.lock) first"
fi
is_version "$version" || die "Cargo.toml's version $version isn't x.y.z or x.y.z-pre"
[[ -z $(git status --porcelain) ]] || die "commit or stash your changes first"
if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
  die "v$version is already tagged: change the version in Cargo.toml first"
fi
# The release builds with --locked, so Cargo.lock must already have this version.
cargo metadata --locked --format-version 1 >/dev/null ||
  die "Cargo.lock doesn't match Cargo.toml: run cargo update --workspace and commit it"
if [[ ! -f CHANGELOG.md ]] || ! grep -q '^## Unreleased *$' CHANGELOG.md; then
  die "CHANGELOG.md needs a '## Unreleased' section with this release's notes"
fi
notes=$(awk '/^## / { if (s) exit; s = /^## Unreleased *$/; next } s' CHANGELOG.md)
[[ -n ${notes//[[:space:]]/} ]] || die "CHANGELOG.md's Unreleased section is empty: write the notes"

# The notes become this version's section, under a fresh, empty Unreleased.
awk -v v="$version" -v d="$(date +%F)" '
  !done && /^## Unreleased *$/ { print; print ""; print "## " v " (" d ")"; done = 1; next } { print }' \
  CHANGELOG.md >CHANGELOG.md.new
mv CHANGELOG.md.new CHANGELOG.md

git add CHANGELOG.md
git commit -q -m "pile $version"
git tag -a "v$version" -F - <<EOF
pile $version

$(scripts/release-notes.sh "$version")
EOF
echo "tagged v$version. Publish it with:"
echo "  git push --atomic origin HEAD v$version"
