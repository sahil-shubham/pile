#!/usr/bin/env bash
# Prints the release notes for a version: its section of CHANGELOG.md (the text under `## <version>`, up
# to the next `## `), else the message of its annotated tag v<version>.
#
#   scripts/release-notes.sh 0.1.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:?usage: scripts/release-notes.sh <version>}

notes=
if [[ -f CHANGELOG.md ]]; then
  notes=$(awk -v v="$version" '
    /^## / { if (s) exit; h = $2; gsub(/[][]/, "", h); s = (h == v); next }
    s' CHANGELOG.md | sed -e '/./,$!d')
fi
if [[ -z ${notes//[[:space:]]/} ]]; then
  # The tag's message, less its first line (the title) and any signature.
  notes=$(git tag -l --format='%(contents:body)' "v$version" | sed -e '/./,$!d')
fi
# Without trailing blank lines.
printf '%s\n' "$notes" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
