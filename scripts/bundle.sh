#!/usr/bin/env bash
# Builds pile.app: the release binary in a signed macOS app bundle.
#
#   scripts/bundle.sh                  build target/release/bundle/pile.app
#   scripts/bundle.sh --install        ... and install it as /Applications/pile.app
#   scripts/bundle.sh --icon           regenerate bundle/pile.icns from bundle/icon.swift
#   PILE_FEATURES=profiler scripts/bundle.sh    build with cargo features (the launch bench does)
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

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=$(git rev-parse --short HEAD 2>/dev/null || echo dev)
app=target/release/bundle/pile.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/pile "$app/Contents/MacOS/pile"
cp bundle/pile.icns "$app/Contents/Resources/pile.icns"
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" bundle/Info.plist >"$app/Contents/Info.plist"

identity=${PILE_SIGN_IDENTITY:-$(security find-identity -v -p codesigning 2>/dev/null |
  sed -nE 's/.*"((Developer ID Application|Apple Development):[^"]*)".*/\1/p' | head -1)}
codesign --force --sign "${identity:--}" "$app" 2>/dev/null
echo "$app (signed: ${identity:-ad hoc})"

if [[ "${1:-}" == "--install" ]]; then
  if pgrep -xq pile; then
    echo "pile is running; quit it (⌘Q) and run this again" >&2
    exit 1
  fi
  rm -rf /Applications/pile.app
  ditto "$app" /Applications/pile.app
  # Tell Launch Services about the new copy (icon, name) right away.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f /Applications/pile.app
  echo "installed /Applications/pile.app"
  echo "for \`pile path[:line]\` in a terminal: ln -sf /Applications/pile.app/Contents/MacOS/pile ~/.local/bin/pile"
fi
