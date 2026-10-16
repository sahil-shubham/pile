#!/usr/bin/env bash
# Builds pile for iOS and runs it: on a simulator, or on an iPhone paired with this Mac.
#
#   scripts/ios.sh sim [--release] [--screenshot out.png]
#   scripts/ios.sh test                     # XCUITest on the simulator: tap, keyboard, typing reach the page
#   scripts/ios.sh device [--debug]         # release by default: a debug GPUI is slow on a phone
#
# The Rust library is crates/pile-ios; the app around it is generated from
# crates/pile-ios/ios/project.yml (XcodeGen; the generated pile.xcodeproj is not checked in), built into target/ios. Signing is automatic with the team in
# project.yml, through the account signed in to Xcode. PILE_IOS_DEVICE picks a device by name or id
# when several are paired.
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer

where=${1:?usage: scripts/ios.sh sim|test|device [--release|--debug] [--screenshot out.png]}
shift
profile=debug
[[ $where == device ]] && profile=release
screenshot=
while (($#)); do
  case $1 in
    --release) profile=release ;;
    --debug) profile=debug ;;
    --screenshot) screenshot=$2; shift ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

case $where in
  sim | test) triple=aarch64-apple-ios-sim sdk=iphonesimulator ;;
  device) triple=aarch64-apple-ios sdk=iphoneos ;;
  *) echo "sim, test or device, not $where" >&2; exit 2 ;;
esac
configuration=Debug
cargo_profile=()
if [[ $profile == release ]]; then
  configuration=Release
  cargo_profile=(--release)
fi

cargo build -p pile-ios --target "$triple" "${cargo_profile[@]}"
lib=$PWD/target/$triple/$profile/libpile_ios.a

xcodegen generate --quiet --spec crates/pile-ios/ios/project.yml
xcode() {
  local action=$1
  shift
  xcodebuild -quiet -project crates/pile-ios/ios/pile.xcodeproj -scheme pile -configuration "$configuration" \
    -sdk "$sdk" -derivedDataPath target/ios/build -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
    PILE_RUST_LIB="$lib" "$@" "$action"
}
build() { xcode build "$@"; }
app=target/ios/build/Build/Products/$configuration-$sdk/pile.app

if [[ $where == sim || $where == test ]]; then
  # The newest iOS runtime's iPhone 17, made once and reused.
  runtime=$(xcrun simctl list runtimes -j | python3 -c \
    'import json,sys; r=[x for x in json.load(sys.stdin)["runtimes"] if x["platform"]=="iOS" and x["isAvailable"]]; print(r[-1]["identifier"] if r else "")')
  [[ -n $runtime ]] || { echo "no iOS simulator runtime: xcodebuild -downloadPlatform iOS" >&2; exit 1; }
  udid=$(xcrun simctl list devices -j | python3 -c \
    "import json,sys; d=json.load(sys.stdin)['devices'].get('$runtime',[]); print(next((x['udid'] for x in d if x['name']=='pile iPhone 17'),''))")
  [[ -n $udid ]] || udid=$(xcrun simctl create "pile iPhone 17" com.apple.CoreSimulator.SimDeviceType.iPhone-17 "$runtime")
  if [[ $where == test ]]; then
    # The on-screen keyboard only shows with the simulator's hardware keyboard disconnected, and
    # that is read when the simulator boots.
    if [[ $(defaults read com.apple.iphonesimulator ConnectHardwareKeyboard 2>/dev/null) != 0 ]]; then
      defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool false
      xcrun simctl shutdown "$udid" 2>/dev/null || true
    fi
    xcrun simctl boot "$udid" 2>/dev/null || true
    xcode test -destination "id=$udid" -resultBundlePath "target/ios/test-$(date +%s).xcresult"
    page=$(xcrun simctl get_app_container "$udid" quest.pile data)/Documents/Pile/days/$(date +%F).md
    echo "== today's page in the simulator ($page)"
    cat "$page"
    exit 0
  fi
  xcrun simctl boot "$udid" 2>/dev/null || true
  build -destination "id=$udid"
  xcrun simctl install "$udid" "$app"
  xcrun simctl terminate "$udid" quest.pile 2>/dev/null || true
  xcrun simctl launch "$udid" quest.pile
  if [[ -n $screenshot ]]; then
    sleep 4
    xcrun simctl io "$udid" screenshot "$screenshot"
  fi
else
  # The paired iPhone's hardware UDID: xcodebuild needs it to register the phone with the team (a
  # build for "any iOS device" can't make a development profile), and devicectl takes it too.
  device=$(xcrun devicectl list devices --json-output /dev/stdout \
    2>/dev/null | python3 -c \
    'import json,os,sys
want=os.environ.get("PILE_IOS_DEVICE", "")
for x in json.load(sys.stdin)["result"]["devices"]:
    h, c = x["hardwareProperties"], x["connectionProperties"]
    names = {x["identifier"], h.get("udid"), x["deviceProperties"].get("name")}
    if h.get("reality") == "physical" and h.get("platform") == "iOS" \
            and c.get("pairingState") == "paired" and (not want or want in names):
        print(h["udid"])
        break')
  [[ -n $device ]] || { echo "no paired iPhone: connect it, trust this Mac, turn on Developer Mode" >&2; exit 1; }
  build -destination "id=$device"
  xcrun devicectl device install app --device "$device" "$app"
  xcrun devicectl device process launch --device "$device" --terminate-existing quest.pile
fi
