#!/usr/bin/env bash
# Keeps /Applications/pile.app on the code in this checkout: the git hooks in .githooks/ run this
# after a commit, merge, rebase or branch switch (`git config core.hooksPath .githooks` turns them
# on). It returns at once and builds in the background, one build at a time; anything asked for
# during a build runs once more after it. A running pile is left alone and starts on the new build
# the next time it opens. Output goes to target/install.log.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
lock=target/.install-lock
log=target/install.log

# A lock left by a build that died (a crash, a reboot) doesn't block the next one.
if [[ -f $lock/pid ]] && ! kill -0 "$(cat "$lock/pid")" 2>/dev/null; then
  rm -rf "$lock"
fi
if ! mkdir "$lock" 2>/dev/null; then
  touch "$lock/again"
  exit 0
fi

(
  echo "$BASHPID" >"$lock/pid"
  trap 'rm -rf "$lock"' EXIT
  while :; do
    rm -f "$lock/again"
    echo "== $(date '+%F %T') $(git rev-parse --short HEAD)"
    scripts/bundle.sh --install-later || echo "install failed"
    [[ -e $lock/again ]] || break
  done
) </dev/null >>"$log" 2>&1 &
