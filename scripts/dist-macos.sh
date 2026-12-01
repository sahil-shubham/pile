#!/usr/bin/env bash
# Builds pile for macOS into target/dist/:
#   pile-macos-universal.dmg          what people download: pile.app beside a link to /Applications
#   pile-macos-universal.app.tar.gz   what the in-app updater downloads: pile.app alone
# Both hold the same pile.app: one universal binary (arm64 and x86_64) for the macOS Info.plist names
# (LSMinimumSystemVersion), signed with a Developer ID and the hardened runtime, notarized and stapled.
# The DMG is signed, notarized and stapled too.
#
#   scripts/dist-macos.sh                   all of the below, in order: a release from this Mac
#   scripts/dist-macos.sh build [<arch>...] the release binary for aarch64 and/or x86_64, built with PILE_RELEASE=1:
#                                           only such a build checks pile.quest for updates by itself
#   scripts/dist-macos.sh resources         what pile.app carries beside it: pile's server (the Worker
#                                           bundle) and THIRD-PARTY-NOTICES.html (scripts/notices.sh)
#   scripts/dist-macos.sh package           pile.app from those, signed and notarized; the DMG; the tarball
#
# The steps meet in target/dist-macos/ (under $CARGO_TARGET_DIR if set), so CI builds each architecture on
# its own machine and packages on a third (.github/workflows/release.yml).
#
# PILE_DIST_ARCHS=aarch64 builds and packages one architecture: a quicker check of the packaging, never a
# release (its pile.app isn't universal, though the files are named so; CI refuses it).
#
# Signing: $PILE_SIGN_IDENTITY (a name or SHA-1 from `security find-identity -v -p codesigning`), else the
# first "Developer ID Application" identity in the keychain.
# Notarization, either:
#   APPLE_API_KEY_PATH, APPLE_API_KEY_ID, APPLE_API_ISSUER   an App Store Connect API key (CI), or
#   PILE_NOTARY_PROFILE                                       a `xcrun notarytool store-credentials` profile
# Without either it skips notarization (a local test build), except under CI, where that's an error.
#
# Info.plist: CFBundleShortVersionString is Cargo.toml's version; CFBundleVersion is the number of commits
# up to HEAD, which grows with every release ($PILE_BUILD_NUMBER overrides it, as a whole number).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh

target=${CARGO_TARGET_DIR:-target}
work=$target/dist-macos
dist=target/dist
app=$work/pile.app
dmg=$dist/pile-macos-universal.dmg
tarball=$dist/pile-macos-universal.app.tar.gz
archs_list=${PILE_DIST_ARCHS:-aarch64 x86_64}
read -ra archs <<<"${archs_list//,/ }"
# The binary is built for the macOS pile.app says it needs.
min_macos=$(plutil -extract LSMinimumSystemVersion raw bundle/Info.plist)

# triple <arch>: Rust's target for aarch64 or x86_64.
triple() {
  case $1 in
    aarch64 | x86_64) echo "$1-apple-darwin" ;;
    *) die "unknown architecture $1 (aarch64 or x86_64)" ;;
  esac
}

# The macOS a Mach-O binary is built for (its LC_BUILD_VERSION minos).
minos() {
  xcrun vtool -show-build "$1" | awk '$1 == "minos" && !v { v = $2 } END { print v }'
}

build() {
  (($#)) || set -- "${archs[@]}"
  mkdir -p "$work"
  local arch rust_target
  for arch; do
    rust_target=$(triple "$arch")
    # One architecture at a time: two fat-LTO links at once outgrow a CI machine's memory.
    PILE_RELEASE=1 MACOSX_DEPLOYMENT_TARGET=$min_macos cargo build --release --locked -p pile --target "$rust_target"
    cp "$target/$rust_target/release/pile" "$work/pile-$arch"
  done
}

resources() {
  mkdir -p "$work"
  # pile's own server, which Settings puts on Cloudflare as it is (crates/pile-sync/src/server_bundle.rs).
  # Needs `rustup target add wasm32-unknown-unknown`.
  cargo run --locked -p pile-server-worker --bin deploy -- bundle "$work/pile-server.bundle"
  # Made afresh, so it lists exactly what this Cargo.lock links.
  scripts/notices.sh >/dev/null
  cp "$target/notices/THIRD-PARTY-NOTICES.html" "$work/THIRD-PARTY-NOTICES.html"
  echo "$work/pile-server.bundle"
  echo "$work/THIRD-PARTY-NOTICES.html"
}

# CFBundleVersion.
build_number() {
  if [[ -n ${PILE_BUILD_NUMBER:-} ]]; then
    echo "$PILE_BUILD_NUMBER"
  elif [[ $(git rev-parse --is-shallow-repository) == true ]]; then
    die "a shallow clone can't count its commits for CFBundleVersion: fetch the whole history, or set PILE_BUILD_NUMBER"
  else
    git rev-list --count HEAD
  fi
}

# The signing identity's SHA-1 (an identity's name is ambiguous once a renewed certificate sits beside the old).
sign_identity() {
  if [[ -n ${PILE_SIGN_IDENTITY:-} ]]; then
    echo "$PILE_SIGN_IDENTITY"
  else
    security find-identity -v -p codesigning | awk '/"Developer ID Application: / && !id { id = $2 } END { print id }'
  fi
}

# sign <codesign options...> <path>: codesign, tried three times: Apple's timestamp server, which every
# signature here asks, now and then doesn't answer.
sign() {
  local attempt
  for attempt in 1 2 3; do
    codesign --force --timestamp --sign "$identity" "$@" && return
    ((attempt < 3)) || return 1
    sleep 10
  done
}

# notarize <file>: submits it to Apple and waits; prints Apple's log and fails unless it's accepted.
notarize() {
  local out status id
  out=$(xcrun notarytool submit "$1" "${notary[@]}" --wait --timeout 1h --output-format json) || true
  status=$(plutil -extract status raw -o - - <<<"$out" 2>/dev/null) || die "notarytool couldn't submit $1: $out"
  id=$(plutil -extract id raw -o - - <<<"$out")
  if [[ $status != Accepted ]]; then
    echo "notarization of $1: $status" >&2
    xcrun notarytool log "$id" "${notary[@]}" >&2 || true
    exit 1
  fi
  echo "notarized $1 ($id)"
}

package() {
  local arch bin slices=()
  if [[ -n ${CI:-} && $(printf '%s\n' "${archs[@]}" | sort | xargs) != "aarch64 x86_64" ]]; then
    die "a release is universal: PILE_DIST_ARCHS=$archs_list is for local checks only"
  fi
  for arch in "${archs[@]}"; do
    triple "$arch" >/dev/null
    bin=$work/pile-$arch
    [[ -f $bin ]] || die "no $bin: run scripts/dist-macos.sh build $arch first"
    [[ $(lipo -archs "$bin") == "${arch/aarch64/arm64}" ]] || die "$bin isn't an $arch binary"
    [[ $(minos "$bin") == "$min_macos" ]] || die "$bin is built for macOS $(minos "$bin"), not $min_macos"
    slices+=("$bin")
  done
  local f
  for f in pile-server.bundle THIRD-PARTY-NOTICES.html; do
    [[ -f $work/$f ]] || die "no $work/$f: run scripts/dist-macos.sh resources first"
  done

  local version build
  version=$(pile_version)
  is_version "$version" || die "Cargo.toml's version $version isn't x.y.z or x.y.z-pre"
  build=$(build_number)
  [[ $build =~ ^[0-9]+$ ]] || die "CFBundleVersion must be a whole number, not $build"

  identity=$(sign_identity)
  [[ -n $identity ]] || die "no Developer ID Application identity in the keychain (or set PILE_SIGN_IDENTITY)"
  notary=()
  if [[ -n ${APPLE_API_KEY_PATH:-} ]]; then
    notary=(--key "$APPLE_API_KEY_PATH" --key-id "${APPLE_API_KEY_ID:?needed with APPLE_API_KEY_PATH}"
      --issuer "${APPLE_API_ISSUER:?needed with APPLE_API_KEY_PATH}")
  elif [[ -n ${PILE_NOTARY_PROFILE:-} ]]; then
    notary=(--keychain-profile "$PILE_NOTARY_PROFILE")
  elif [[ -n ${CI:-} ]]; then
    die "CI builds must be notarized: set APPLE_API_KEY_PATH, APPLE_API_KEY_ID and APPLE_API_ISSUER"
  fi

  rm -rf "$app" "$work/dmg" "$work/pile.zip"
  rm -f "$dmg" "$dmg.minisig" "$tarball" "$tarball.minisig"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dist"
  if ((${#slices[@]} > 1)); then
    lipo -create -output "$app/Contents/MacOS/pile" "${slices[@]}"
  else
    cp "${slices[0]}" "$app/Contents/MacOS/pile"
  fi
  # CI's artifacts don't keep the executable bit.
  chmod 755 "$app/Contents/MacOS/pile"
  cp bundle/pile.icns "$work/pile-server.bundle" LICENSE NOTICE "$work/THIRD-PARTY-NOTICES.html" "$app/Contents/Resources/"
  (cd "$app/Contents/Resources" && shasum -a 256 pile-server.bundle >pile-server.bundle.sha256)
  sed -e "s/@VERSION@/$version/g" -e "s/@BUILD@/$build/g" bundle/Info.plist >"$app/Contents/Info.plist"
  plutil -lint -s "$app/Contents/Info.plist"

  # The hardened runtime with no entitlements: pile has no JIT, loads no plug-ins or other people's
  # libraries, sends no Apple Events, keeps its secrets in the login keychain (no access groups) and
  # uses no camera, microphone, location, contacts or photos.
  sign --options runtime "$app"
  codesign --verify --deep --strict --verbose=2 "$app"
  local signature
  signature=$(codesign -dvv "$app" 2>&1)
  [[ $signature == *"flags=0x10000(runtime)"* ]] || die "$app isn't signed with the hardened runtime"
  [[ $signature == *"Timestamp="* ]] || die "$app's signature has no secure timestamp"
  local signer
  signer=$(sed -n 's/^Authority=//p' <<<"$signature" | awk 'NR == 1')
  echo "$app: $(lipo -archs "$app/Contents/MacOS/pile"), $version ($build), signed by $signer"

  if ((${#notary[@]})); then
    ditto -c -k --keepParent "$app" "$work/pile.zip"
    notarize "$work/pile.zip"
    rm "$work/pile.zip"
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    spctl --assess --type execute --verbose=2 "$app"
  else
    echo "notarization skipped: no credentials (PILE_NOTARY_PROFILE, or an App Store Connect API key)" >&2
  fi

  # The update: a tarball whose only entry is pile.app, with no AppleDouble (._) files or extended attributes.
  COPYFILE_DISABLE=1 tar --no-mac-metadata --no-xattrs -czf "$tarball" -C "$work" pile.app

  # The download: pile.app beside a link to /Applications, to drag it onto.
  local stage=$work/dmg attempt
  mkdir -p "$stage"
  ditto "$app" "$stage/pile.app"
  ln -s /Applications "$stage/Applications"
  # hdiutil now and then fails with "Resource busy" on CI machines; a retry gets through.
  for attempt in 1 2 3; do
    hdiutil create -quiet -volname pile -srcfolder "$stage" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$dmg" && break
    ((attempt < 3)) || die "hdiutil couldn't make $dmg"
    sleep 5
  done
  rm -rf "$stage"
  sign "$dmg"
  codesign --verify --strict --verbose=2 "$dmg"
  if ((${#notary[@]})); then
    notarize "$dmg"
    xcrun stapler staple "$dmg"
    xcrun stapler validate "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
  fi
  stat -f '%N: %z bytes' "$tarball" "$dmg"
}

# Each step on its own line: a function run as part of an `&&` list would ignore `set -e`.
case ${1:-} in
  build)
    shift
    build "$@"
    ;;
  resources) resources ;;
  package) package ;;
  '')
    build
    resources
    package
    ;;
  *) die "usage: scripts/dist-macos.sh [build [<arch>...] | resources | package]" ;;
esac
