#!/usr/bin/env bash
# Every Quint spec in specs/, checked end to end (specs/README.md): the toolchain installed if
# it's missing (pinned: Quint from specs/toolchain/package-lock.json, Apalache, a Temurin JRE,
# all under ~/.cache/pile-formal), then each spec's checks from specs/checks/*.sh (typecheck;
# invariants with TLC and Apalache, bounded and inductive; temporal properties with TLC under
# fairness; the older designs that must fail), the model traces generated from fixed seeds into
# target/specs/traces, and the replay tests (crates/pile-specs) over those traces and over the
# checked-in fixtures, then the Verus proofs over the code (scripts/check-verus.sh). A summary at
# the end; exit 1 if anything didn't go as it must.
#
#   scripts/check-specs.sh               everything
#   scripts/check-specs.sh <regex>       only the checks and traces whose names match (and the
#                                        replays, unless --no-replay)
#   --no-replay                          skip cargo test
#   --no-verus                           skip scripts/check-verus.sh
#   --fixtures                           copy the generated seed traces over the fixtures
#                                        (crates/pile-specs/fixtures) after the replays pass
#
# Logs: target/specs/logs/<check>.log.
set -uo pipefail
# All of it read before any of it runs, so the file can change under a run.
{

ROOT=$(cd "$(dirname "$0")/.." && pwd)
FORMAL=${PILE_FORMAL:-$HOME/.cache/pile-formal}

QUINT_VERSION=0.33.1
APALACHE_VERSION=0.62.4
APALACHE_SHA256=8ac8488422c30d552735bae11b92a2d014d8e02e8608702acc08f9a2d8a9abb2
JRE_VERSION=21.0.13+9

OUT=$ROOT/target/specs
LOGS=$OUT/logs
TRACES=$OUT/traces
FIXTURES=$ROOT/crates/pile-specs/fixtures

FILTER=""
REPLAY=1
VERUS=1
UPDATE_FIXTURES=0
for arg in "$@"; do
  case $arg in
    --no-replay) REPLAY=0 ;;
    --no-verus) VERUS=0 ;;
    --fixtures) UPDATE_FIXTURES=1 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    -*) echo "unknown option $arg" >&2; exit 2 ;;
    *) FILTER=$arg ;;
  esac
done

say() { printf '%s\n' "$*" >&2; }
die() { say "check-specs: $*"; exit 1; }
now() { perl -MTime::HiRes=time -e 'printf "%.3f", time'; }
sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }

# --- The toolchain --------------------------------------------------------------------------

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) JRE_PLATFORM=aarch64_mac; JRE_SHA256=225bab0a09491ef06835488cd942f5d2befa9a0410a2484f0c8bbcf7506ec09a ;;
  Darwin-x86_64) JRE_PLATFORM=x64_mac; JRE_SHA256=c909674b1c10c261b9a3fb7e9c0efebd303e33f88a4fe84be7135b5e2d711f89 ;;
  Linux-x86_64) JRE_PLATFORM=x64_linux; JRE_SHA256=a535a1df9c6284d9618872984e026ae0352d1f7e9e0605425c0e6114f47351dd ;;
  Linux-aarch64) JRE_PLATFORM=aarch64_linux; JRE_SHA256=b1734db7ade49c3f6acc6ae06233b8c2dd90e3e2f00f67000ae1c972aaa64d8c ;;
  *) die "no pinned JRE for $(uname -s) $(uname -m)" ;;
esac

JRE_DIR=$FORMAL/java/jdk-$JRE_VERSION-jre
if [[ $(uname -s) == Darwin ]]; then JAVA_HOME=$JRE_DIR/Contents/Home; else JAVA_HOME=$JRE_DIR; fi
QUINT_DIR=$FORMAL/quint
export QUINT_HOME=$QUINT_DIR/home
APALACHE_DIR=$QUINT_HOME/apalache-dist-$APALACHE_VERSION
export JAVA_HOME
export PATH=$JAVA_HOME/bin:$QUINT_DIR/node_modules/.bin:$PATH

# A download, checked against its pinned SHA-256.
fetch() {
  local url=$1 sum=$2 to=$3
  say "  downloading $url"
  curl -fsSL --retry 3 -o "$to" "$url" || die "download failed: $url"
  [[ $(sha256 "$to") == "$sum" ]] || { rm -f "$to"; die "checksum mismatch: $url"; }
}

install_jre() {
  [[ -x $JAVA_HOME/bin/java ]] && return
  say "installing Temurin JRE $JRE_VERSION into $FORMAL/java"
  mkdir -p "$FORMAL/java"
  local v=${JRE_VERSION/+/_}
  local tgz=$FORMAL/java/jre.tar.gz
  fetch "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-${JRE_VERSION/+/%2B}/OpenJDK21U-jre_${JRE_PLATFORM}_hotspot_${v}.tar.gz" "$JRE_SHA256" "$tgz"
  tar -xzf "$tgz" -C "$FORMAL/java" && rm -f "$tgz"
  [[ -x $JAVA_HOME/bin/java ]] || die "the JRE isn't at $JAVA_HOME"
}

install_quint() {
  command -v node >/dev/null || die "Node.js (18 or later) is needed for Quint: https://nodejs.org"
  local have=""
  [[ -f $QUINT_DIR/node_modules/@informalsystems/quint/package.json ]] &&
    have=$(node -p "require('$QUINT_DIR/node_modules/@informalsystems/quint/package.json').version")
  if [[ $have == "$QUINT_VERSION" ]] && cmp -s "$ROOT/specs/toolchain/package-lock.json" "$QUINT_DIR/package-lock.json"; then
    return
  fi
  say "installing Quint $QUINT_VERSION into $QUINT_DIR (npm ci, from specs/toolchain/package-lock.json)"
  mkdir -p "$QUINT_DIR"
  cp "$ROOT/specs/toolchain/package.json" "$ROOT/specs/toolchain/package-lock.json" "$QUINT_DIR/"
  (cd "$QUINT_DIR" && npm ci --ignore-scripts --no-audit --no-fund >/dev/null) || die "npm ci failed in $QUINT_DIR"
}

install_apalache() {
  [[ -f $APALACHE_DIR/apalache/lib/apalache.jar ]] && return
  say "installing Apalache $APALACHE_VERSION into $APALACHE_DIR"
  mkdir -p "$APALACHE_DIR"
  local tgz=$APALACHE_DIR/apalache.tgz
  fetch "https://github.com/apalache-mc/apalache/releases/download/v$APALACHE_VERSION/apalache.tgz" "$APALACHE_SHA256" "$tgz"
  tar -xzf "$tgz" -C "$APALACHE_DIR" && rm -f "$tgz"
}

install_jre
install_quint
install_apalache
[[ $(quint --version 2>/dev/null) == "$QUINT_VERSION" ]] || die "quint on PATH isn't $QUINT_VERSION"

mkdir -p "$LOGS" "$TRACES" "$OUT/tmp" "$OUT/apalache"
# TLC keeps its states under the temporary folder: in target/, never the system's.
export TMPDIR=$OUT/tmp
# TLC's heap (Quint's default is 8 GB).
TLC_CONFIG=$OUT/tlc.json
printf '{ "maxHeap": "-Xmx4G" }\n' >"$TLC_CONFIG"

# One Apalache server for every `quint verify` of this run (each would start its own JVM
# otherwise), on a free port, in target/specs/apalache (it writes its run folders where it
# starts). Runs side by side don't share it.
PORT=$(perl -MIO::Socket::INET -e 'my $s = IO::Socket::INET->new(Listen => 1, LocalAddr => "127.0.0.1", LocalPort => 0) or die; print $s->sockport')
(cd "$OUT/apalache" && exec perl -e 'setpgrp; exec @ARGV' "$APALACHE_DIR/apalache/bin/apalache-mc" server --port="$PORT") >"$LOGS/apalache-server-$PORT.log" 2>&1 &
APALACHE_PID=$!
cleanup() {
  kill -TERM -- "-$APALACHE_PID" 2>/dev/null; kill "$APALACHE_PID" 2>/dev/null
  (( ${FAILED:-1} )) || rm -f "$LOGS/apalache-server-$PORT.log"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
for _ in $(seq 1 120); do
  perl -MIO::Socket::INET -e "IO::Socket::INET->new(PeerAddr => '127.0.0.1:$PORT') or exit 1" 2>/dev/null && break
  kill -0 "$APALACHE_PID" 2>/dev/null || die "the Apalache server didn't start: $LOGS/apalache-server-$PORT.log"
  sleep 0.5
done
ENDPOINT=localhost:$PORT

# --- What specs/checks/*.sh use -------------------------------------------------------------

SUMMARY=()
MADE=()
FAILED=0

selected() { [[ -z $FILTER || $1 =~ $FILTER ]]; }

# Runs `quint "$@"` in specs/ with a time limit (its whole process group killed past it):
# sets CODE (its exit), RESULT (ok | violation | timeout | error) and SECONDS_TAKEN.
run_quint() {
  local log=$1 limit=$2; shift 2
  local start
  start=$(now)
  (cd "$ROOT/specs" && exec perl -e 'setpgrp; exec @ARGV' quint "$@") >"$log" 2>&1 &
  local pid=$!
  ( sleep "$limit"; kill -TERM -- "-$pid" 2>/dev/null; sleep 5; kill -KILL -- "-$pid" 2>/dev/null ) >/dev/null 2>&1 &
  local watchdog=$!
  wait "$pid"; CODE=$?
  pkill -P "$watchdog" 2>/dev/null; kill "$watchdog" 2>/dev/null; wait "$watchdog" 2>/dev/null
  SECONDS_TAKEN=$(perl -e "printf '%.1f', $(now) - $start")
  if (( CODE == 143 || CODE == 137 )); then RESULT=timeout
  elif (( CODE == 0 )) && grep -q '^\[ok\]' "$log"; then RESULT=ok
  elif grep -q '^\[violation\]' "$log"; then RESULT=violation
  else RESULT=error
  fi
}

# What a run found, for the summary: TLC's state count, or Apalache's depth.
detail() {
  local log=$1 states
  states=$(grep -Eo '[0-9,]+ distinct states found' "$log" | tail -1 | cut -d' ' -f1)
  [[ -n $states ]] && { printf '%s states' "$states"; return; }
  grep -q 'inductive' "$log" 2>/dev/null && { printf 'inductive'; return; }
  printf ''
}

record() {
  local name=$1 want=$2 got=$3 secs=$4 note=$5
  local mark=PASS
  if [[ $got != "$want" ]]; then mark=FAIL; FAILED=1; fi
  SUMMARY+=("$(printf '%-4s  %-52s  want %-9s got %-9s %7ss  %s' "$mark" "$name" "$want" "$got" "$secs" "$note")")
  say "$(printf '%-4s %s (%ss, %s)' "$mark" "$name" "$secs" "$got")"
}

# typecheck <spec.qnt>
typecheck() {
  local spec=$1 name="typecheck ${1%.qnt}"
  selected "$name" || return 0
  run_quint "$LOGS/typecheck-${spec%.qnt}.log" 120 typecheck "$spec"
  (( CODE == 0 )) && RESULT=ok || RESULT=error
  record "$name" ok "$RESULT" "$SECONDS_TAKEN" ""
}

# must_pass <name> <seconds> -- <quint args...>: the checker finds nothing.
# must_fail <name> <seconds> -- <quint args...>: the checker finds the violation (anything else,
# a pass, an error or a timeout, is a failure of the check).
check() {
  local want=$1 name=$2 limit=$3; shift 4
  selected "$name" || return 0
  local args=("$@")
  [[ ${args[0]} == verify ]] && args+=(--server-endpoint "$ENDPOINT" --tlc-config "$TLC_CONFIG" --verbosity 3)
  run_quint "$LOGS/$name.log" "$limit" "${args[@]}"
  record "$name" "$want" "$RESULT" "$SECONDS_TAKEN" "$(detail "$LOGS/$name.log")"
  # TLC's states for this check (gigabytes for the liveness ones); checks run one at a time, so
  # nothing else is using them. Left behind, a full run filled the disk (2026-10-31: 18 GB).
  find "$OUT/tmp" -mindepth 1 -delete 2>/dev/null || true
}
must_pass() { check ok "$@"; }
must_fail() { check violation "$@"; }

# traces <spec> <name> <seed> <n> -- <quint run args...>: n random traces of the model, from a
# fixed seed, into target/specs/traces/<spec>/<name>N.itf.json (N from 0).
traces() {
  local spec=$1 name=$2 seed=$3 n=$4; shift 5
  selected "traces $spec/$name" || return 0
  mkdir -p "$TRACES/$spec"
  rm -f "$TRACES/$spec/$name"[0-9]*.itf.json
  run_quint "$LOGS/traces-$spec-$name.log" 600 run --mbt --seed "$seed" --n-traces "$n" --out-itf "$TRACES/$spec/$name.itf.json" "$@"
  local made
  made=$(find "$TRACES/$spec" -name "$name[0-9]*.itf.json" | wc -l | tr -d ' ')
  [[ $RESULT == ok && $made == "$n" ]] || RESULT="$RESULT/$made"
  record "traces $spec/$name" ok "$RESULT" "$SECONDS_TAKEN" "$made traces, seed $seed"
  MADE+=("$spec/$name")
}

# counterexample <spec> <name> <seed> -- <quint run args with --invariant...>: the simulator's
# trace to the violation, into target/specs/traces/<spec>/<name>.itf.json.
counterexample() {
  local spec=$1 name=$2 seed=$3; shift 4
  selected "traces $spec/$name" || return 0
  mkdir -p "$TRACES/$spec"
  rm -f "$TRACES/$spec/$name.itf.json"
  run_quint "$LOGS/traces-$spec-$name.log" 600 run --mbt --seed "$seed" --out-itf "$TRACES/$spec/$name.itf.json" "$@"
  [[ -s $TRACES/$spec/$name.itf.json ]] || RESULT="$RESULT/none"
  record "traces $spec/$name" violation "$RESULT" "$SECONDS_TAKEN" "seed $seed"
  MADE+=("$spec/$name")
}

# --- The checks ------------------------------------------------------------------------------

START=$(now)
for checks in "$ROOT"/specs/checks/*.sh; do
  say "== ${checks#"$ROOT"/}"
  # shellcheck source=/dev/null
  source "$checks"
done

# --- The replays -----------------------------------------------------------------------------

replay() {
  local name=$1; shift
  local log=$LOGS/$name.log start code
  start=$(now)
  (cd "$ROOT" && "$@") >"$log" 2>&1; code=$?
  local secs tests
  secs=$(perl -e "printf '%.1f', $(now) - $start")
  tests=$(grep -Eo 'test result: [A-Za-z]+\. [0-9]+ passed; [0-9]+ failed' "$log" | awk '{p+=$4; f+=$6} END {printf "%d passed, %d failed", p, f}')
  local failed
  failed=$(grep -E '^test .* FAILED$' "$log" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/' | tr '\n' ' ')
  [[ -n $failed ]] && tests="$tests: $failed"
  record "$name" ok "$([[ $code == 0 ]] && echo ok || echo error)" "$secs" "$tests"
}

if (( REPLAY )); then
  say "== replays (crates/pile-specs)"
  replay "replay over generated traces" env PILE_SPECS_TRACES="$TRACES" cargo test -p pile-specs --no-fail-fast
  if (( UPDATE_FIXTURES && ! FAILED )); then
    # The seed traces of the sets made in this run: the first two of each random set, every
    # counterexample; the fixtures they replace removed.
    for made in ${MADE[@]+"${MADE[@]}"}; do
      spec=${made%%/*} name=${made#*/}
      mkdir -p "$FIXTURES/$spec"
      rm -f "$FIXTURES/$spec/$name.itf.json" "$FIXTURES/$spec/$name"[0-9]*.itf.json
      for t in "$TRACES/$spec/$name.itf.json" "$TRACES/$spec/${name}0.itf.json" "$TRACES/$spec/${name}1.itf.json"; do
        [[ -f $t ]] && cp "$t" "$FIXTURES/$spec/"
      done
    done
    say "fixtures updated: ${MADE[*]-none}"
  fi
  replay "replay over fixtures" env -u PILE_SPECS_TRACES cargo test -p pile-specs --no-fail-fast
fi

# --- Verus ----------------------------------------------------------------------------------

if (( VERUS )); then
  say "== verus (scripts/check-verus.sh)"
  verus_out=$("$ROOT/scripts/check-verus.sh" ${FILTER:+"$FILTER"})
  verus_code=$?
  while IFS= read -r line; do
    [[ -n $line ]] && SUMMARY+=("$line")
  done <<<"$verus_out"
  if (( verus_code )); then
    FAILED=1
    grep -q '^FAIL' <<<"$verus_out" || record "verus" ok error 0 "scripts/check-verus.sh exited $verus_code"
  fi
fi

TOTAL=$(perl -e "printf '%.0f', $(now) - $START")
say ""
say "check-specs: $(printf '%s\n' "${SUMMARY[@]}" | grep -c '^PASS') passed, $(printf '%s\n' "${SUMMARY[@]}" | grep -c '^FAIL') failed, ${TOTAL}s (logs: target/specs/logs)"
printf '%s\n' "${SUMMARY[@]}"
exit $FAILED
}
