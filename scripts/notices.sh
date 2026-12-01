#!/usr/bin/env bash
# Writes target/notices/THIRD-PARTY-NOTICES.html (under $CARGO_TARGET_DIR if set): the licences of the crates
# pile.app links, by cargo-about (about.toml, about.hbs), then what no crate's metadata lists: the files in
# licenses/ (code ported into pile, the KaTeX fonts, syntect's grammars) and the notices kept beside the code
# they cover. scripts/bundle.sh copies it into pile.app.
#
#   scripts/notices.sh      needs `cargo install --locked cargo-about --features cli`
set -euo pipefail
cd "$(dirname "$0")/.."

target=${CARGO_TARGET_DIR:-target}
out=$target/notices/THIRD-PARTY-NOTICES.html
mkdir -p "$(dirname "$out")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cargo about generate --locked --fail -m crates/pile/Cargo.toml -c about.toml -o "$work/crates.html" about.hbs

escape() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }
# A section: its title, then a file's text (the first line of a licenses/ file is its title).
section() {
  printf '<h3>%s</h3>\n<pre>' "$(printf '%s' "$1" | escape)"
  escape
  printf '</pre>\n'
}
{
  for f in licenses/*.txt; do
    tail -n +3 "$f" | section "$(head -1 "$f")"
  done
  section "pulldown-cmark (MIT License)" <crates/pile-markdown/src/pulldown/LICENSE
  section "Lucide and Feather icons (ISC License, MIT License)" <crates/pile/assets/icons/LICENSE
  sed -n 's/^# \{0,1\}//p' crates/pile-sync/src/bip39-english.txt | section "BIP-39 English word list (MIT License)"
} >"$work/hand-written.html"

awk -v extra="$work/hand-written.html" '
  /<!-- pile:hand-written -->/ { while ((getline line < extra) > 0) print line; next }
  { print }
' "$work/crates.html" >"$out"
echo "$out"
