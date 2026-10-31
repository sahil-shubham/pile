#!/usr/bin/env bash
# Builds pile for iOS and runs it: on a simulator, or on an iPhone paired with this Mac.
#
#   scripts/ios.sh sim [--release] [--screenshot out.png] [--editor]
#   scripts/ios.sh test                     # XCUITest on the simulator: tap, keyboard, typing reach the page
#   scripts/ios.sh device [--debug] [--sync] [--editor] # release by default: a debug GPUI is slow on a phone.
#                                           # --sync: the phone joins this Mac's sync (`pile sync invite iPhone`:
#                                           # a key of its own, after Cloudflare asks in the browser)
#                                           # --editor: opens the new editor's device-test page instead of
#                                           # pile (PILE_EDITOR_DEMO=1; docs/research/editor-core/e4/device-test.md)
#   scripts/ios.sh bench [N] [--pile DIR]   # N measured launches on the iPhone (default 20, after the
#                                           # first launch after install and 2 warm-ups), against
#                                           # bench/budgets-ios.json; the phone must be unlocked and awake.
#                                           # --pile: on a copy of DIR (never written) instead of an
#                                           # empty pile
#
# The Rust library is crates/pile-ios; the app around it is generated from
# crates/pile-ios/ios/project.yml (XcodeGen; the generated pile.xcodeproj is not checked in), built
# into target/ios. Signing is automatic with the team in
# project.yml, through the account signed in to Xcode. PILE_IOS_DEVICE picks a device by name or id
# when several are paired.
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer

where=${1:?usage: scripts/ios.sh sim|test|device|bench [--release|--debug] [--screenshot out.png]}
shift
profile=debug
[[ $where == device || $where == bench ]] && profile=release
screenshot=
runs=20
pile_src=
join_sync=
editor_demo=
while (($#)); do
  case $1 in
    --release) profile=release ;;
    --debug) profile=debug ;;
    --screenshot) screenshot=$2; shift ;;
    --pile) pile_src=$2; shift ;;
    --sync) join_sync=1 ;;
    --editor) editor_demo=1 ;;
    [0-9]*) runs=$1 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

case $where in
  sim | test) triple=aarch64-apple-ios-sim sdk=iphonesimulator ;;
  device | bench) triple=aarch64-apple-ios sdk=iphoneos ;;
  *) echo "sim, test, device or bench, not $where" >&2; exit 2 ;;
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
# The build's CFBundleVersion is the commit, as on the Mac (bundle.sh): Send Feedback's diagnostics say it.
build_version=$(git rev-parse --short HEAD 2>/dev/null || echo dev)
xcode() {
  local action=$1
  shift
  xcodebuild -quiet -project crates/pile-ios/ios/pile.xcodeproj -scheme pile -configuration "$configuration" \
    -sdk "$sdk" -derivedDataPath target/ios/build -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
    PILE_RUST_LIB="$lib" CURRENT_PROJECT_VERSION="$build_version" "$@" "$action"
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
  if [[ -n $editor_demo ]]; then
    SIMCTL_CHILD_PILE_EDITOR_DEMO=1 xcrun simctl launch "$udid" quest.pile
  else
    xcrun simctl launch "$udid" quest.pile
  fi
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
  if [[ -n $join_sync ]]; then
    # The link holds the phone's key and the encryption key: it goes from this Mac straight into
    # the app's own folder, where the app joins with it on launch and deletes it. On a bucket
    # pile made with Cloudflare the phone gets a key of its own (Cloudflare asks in the browser).
    link_file=$(mktemp)
    trap 'rm -f "$link_file"' EXIT
    pile sync invite iPhone >"$link_file"
    xcrun devicectl device copy to --device "$device" --domain-type appDataContainer \
      --domain-identifier quest.pile --source "$link_file" \
      --destination "Library/Application Support/pile/sync-link" >/dev/null
  fi
  if [[ $where == device ]]; then
    if [[ -n $editor_demo ]]; then
      xcrun devicectl device process launch --device "$device" --terminate-existing \
        --environment-variables '{"PILE_EDITOR_DEMO":"1"}' quest.pile
    else
      xcrun devicectl device process launch --device "$device" --terminate-existing quest.pile
    fi
    exit 0
  fi

  # Measured launches, as `scripts/bench.sh --launch` does on the Mac. Fail closed: a locked phone
  # won't launch the app, and a number from a phone that isn't showing it isn't pile's.
  locked=$(xcrun devicectl device info lockState --device "$device" --json-output /dev/stdout 2>/dev/null |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["passcodeRequired"])')
  [[ $locked == False ]] || { echo "bench: unlock the iPhone (and set Auto-Lock to Never)" >&2; exit 2; }
  records=$(mktemp)
  trap 'rm -f "$records"' EXIT
  warmups=2
  if [[ -n $pile_src ]]; then
    xcrun devicectl device copy to --device "$device" --domain-type appDataContainer \
      --domain-identifier quest.pile --source "$pile_src/." --destination Documents/bench \
      --remove-existing-content true >/dev/null
  fi
  for ((i = 0; i < runs + warmups + 1; i++)); do
    # The first launch after install empties the scratch pile (unless it's a copy); the rest type
    # into it.
    env='{"PILE_BENCH":"1"}'
    ((i == 0)) && [[ -z $pile_src ]] && env='{"PILE_BENCH":"1","PILE_BENCH_FRESH":"1"}'
    xcrun devicectl device process launch --device "$device" --terminate-existing --console \
      --environment-variables "$env" quest.pile 2>/dev/null | grep '^{' >>"$records" || true
  done
  bytes=$(stat -f %z "$app/pile")
  printf '{"bench":"app_binary","value":%s,"unit":"MB"}\n' "$(awk -v b="$bytes" 'BEGIN { printf "%.1f", b / 1048576 }')"
  python3 - "$records" <<'EOF'
import json, sys
records = [json.loads(l) for l in open(sys.argv[1])]
first = next((r for r in records if r.get("k") == "launch"), None)
if first:
    phases = " · ".join(f"{a} {t:.0f}" for a, t in first["marks"])
    print(f"first launch after install: exec → typing {first.get('exec_to_typeable_ms')} ms ({phases})", file=sys.stderr)
states = [r for r in records if r.get("k") == "device"]
if states:
    seen = sorted({(s["thermal"], s["low_power"], s["battery"]) for s in states})
    print(f"phone during the runs (thermal, low power, battery): {seen}", file=sys.stderr)
EOF
  python3 scripts/bench_summary.py $((warmups + 1)) --budgets bench/budgets-ios.json <"$records" || failed=1
  # Merging, as on the Mac (`cargo bench -p pile-merge --bench merge`), on this phone.
  day_ms=$(python3 -c 'import json; print(json.load(open("bench/budgets-ios.json"))["merge_day_ms"])')
  xcrun devicectl device process launch --device "$device" --terminate-existing --console \
    --environment-variables '{"PILE_BENCH_MERGE":"1"}' quest.pile 2>/dev/null | grep '^{' |
    python3 -c '
import json, sys
budget, over = float(sys.argv[1]), False
for line in sys.stdin:
    r = json.loads(line)
    gate = budget if r["bench"].startswith("merge_day") else None
    r["budget"], r["over"] = gate, gate is not None and r["value"] > gate
    over |= r["over"]
    print(json.dumps(r))
sys.exit(int(over))' "$day_ms" || failed=1
  exit "${failed:-0}"
fi
