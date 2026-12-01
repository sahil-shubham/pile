#!/usr/bin/env bash
# Builds pile.app: the release binary in a signed macOS app bundle.
#
#   scripts/bundle.sh                  build target/release/bundle/pile.app (under $CARGO_TARGET_DIR if set)
#   scripts/bundle.sh --install        ... install it as /Applications/pile.app, with `pile` in ~/.local/bin;
#                                      a running pile quits (saving, as ⌘Q does) and comes back on the new build
#   scripts/bundle.sh --install-later  ... install it, leaving a running pile alone until it next starts
#                                      (what the git hooks run: scripts/install-latest.sh)
#   scripts/bundle.sh --icon           regenerate bundle/pile.icns from bundle/icon.swift
#   PILE_FEATURES=profiler scripts/bundle.sh    build with cargo features (the launch bench does)
#
# pile.app carries pile's own server (the Cloudflare Worker Settings puts up for a new pile):
# built once here (release, default features; needs `rustup target add wasm32-unknown-unknown`)
# into Contents/Resources/pile-server.bundle, beside its SHA-256 (pile-server.bundle.sha256).
# pile uploads that file as it is; it never builds the Worker itself.
#
# It also carries LICENSE, NOTICE and THIRD-PARTY-NOTICES.html in Contents/Resources; the last is
# target/notices/THIRD-PARTY-NOTICES.html, made by scripts/notices.sh when it isn't there yet.
#
# Signing: $PILE_SIGN_IDENTITY, else the first "Developer ID Application" or "Apple Development"
# identity in your keychain, else ad hoc. A real identity keeps the app's identity stable across
# rebuilds, so macOS remembers "Always Allow" for pile's keychain item.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "${1:-}" == "--icon" ]]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  swift bundle/icon.swift "$work/icon.png"
  mkdir "$work/pile.iconset"
  for px in 16 32 128 256 512; do
    sips -z $px $px "$work/icon.png" --out "$work/pile.iconset/icon_${px}x${px}.png" >/dev/null
    sips -z $((px * 2)) $((px * 2)) "$work/icon.png" --out "$work/pile.iconset/icon_${px}x${px}@2x.png" >/dev/null
  done
  iconutil -c icns "$work/pile.iconset" -o bundle/pile.icns
  echo "bundle/pile.icns"
  exit 0
fi

features=()
[[ -n "${PILE_FEATURES:-}" ]] && features=(--features "$PILE_FEATURES")
cargo build --release -q -p pile "${features[@]+"${features[@]}"}"
target=${CARGO_TARGET_DIR:-target}
server_bundle=$target/release/pile-server.bundle
cargo run -q -p pile-server-worker --bin deploy -- bundle "$server_bundle"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=$(git rev-parse --short HEAD 2>/dev/null || echo dev)
app=$target/release/bundle/pile.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/release/pile" "$app/Contents/MacOS/pile"
cp bundle/pile.icns "$app/Contents/Resources/pile.icns"
cp "$server_bundle" "$app/Contents/Resources/pile-server.bundle"
(cd "$app/Contents/Resources" && shasum -a 256 pile-server.bundle >pile-server.bundle.sha256)
notices=$target/notices/THIRD-PARTY-NOTICES.html
[[ -f "$notices" ]] || scripts/notices.sh >/dev/null
cp LICENSE NOTICE "$notices" "$app/Contents/Resources/"
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" bundle/Info.plist >"$app/Contents/Info.plist"

identity=${PILE_SIGN_IDENTITY:-$(security find-identity -v -p codesigning 2>/dev/null |
  sed -nE 's/.*"((Developer ID Application|Apple Development):[^"]*)".*/\1/p' | head -1)}
codesign --force --sign "${identity:--}" "$app" 2>/dev/null
echo "$app (signed: ${identity:-ad hoc})"

if [[ "${1:-}" == --install || "${1:-}" == --install-later ]]; then
  installed=/Applications/pile.app
  running=$(pgrep -f "^$installed/Contents/MacOS/pile" || true)
  if [[ -n $running && $1 == --install ]]; then
    # Quit it the way ⌘Q does, so it saves every open page first.
    osascript -e 'tell application id "quest.pile" to quit' >/dev/null
    for _ in $(seq 50); do
      pgrep -qf "^$installed/Contents/MacOS/pile" || break
      sleep 0.2
    done
    if pgrep -qf "^$installed/Contents/MacOS/pile"; then
      echo "pile didn't quit; nothing installed" >&2
      exit 1
    fi
  fi
  # Copy beside it, then swap, so there's never a half-copied pile.app. A pile still running keeps
  # the build it started with.
  rm -rf "/Applications/.pile.app.new"
  ditto "$app" "/Applications/.pile.app.new"
  rm -rf "$installed"
  mv "/Applications/.pile.app.new" "$installed"
  # Tell Launch Services about the new copy (icon, name) right away.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$installed"
  echo "installed $installed ($build)"
  # `pile`, `pile .`, `pile path[:line]` in a terminal. Only ever replaces a link, never a file.
  cli="$HOME/.local/bin/pile"
  if [[ -e "$cli" && ! -L "$cli" ]]; then
    echo "$cli exists and isn't a link; left alone" >&2
  else
    mkdir -p "$(dirname "$cli")"
    ln -sfn /Applications/pile.app/Contents/MacOS/pile "$cli"
    echo "linked $cli"
    [[ ":$PATH:" == *":$HOME/.local/bin:"* ]] || echo "add ~/.local/bin to your PATH to use it" >&2
  fi
  if [[ -n $running && $1 == --install ]]; then
    open -b quest.pile
    echo "restarted pile"
  elif [[ -n $running ]]; then
    echo "pile is still running the previous build; the new one starts next time"
  fi
fi
