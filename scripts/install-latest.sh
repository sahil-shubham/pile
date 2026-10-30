#!/usr/bin/env bash
# Keeps /Applications/pile.app on the latest commit: the git hooks in .githooks/ run this after a
# commit, merge, rebase or branch switch (`git config core.hooksPath .githooks` turns them on). It
# builds the commit HEAD is on, never uncommitted edits: that commit is checked out into
# target/install-tree and built there, into its own target-install/ (about 2 GB). Only installs
# build there, so nothing else (a bench with other features, a build from another checkout, the
# sweep of target/) throws its cache away: a commit rebuilds only what it changed. It returns at
# once and builds in the background, one build at a time; a commit made during a build is built
# once more after it. A running pile is left alone and starts on the new build the next time it
# opens. Output goes to target/install.log.
#
#   PILE_INSTALL_DRY=1 scripts/install-latest.sh   build the commit but don't install it
set -euo pipefail
cd "$(dirname "$0")/.."
# Hooks run with git's variables pointing at this checkout; the build tree needs its own.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
# Only the main checkout installs. The hooks path is relative (.githooks), so every worktree runs
# these hooks too: `git worktree add` (a post-checkout) and commits made in a worktree (a bench
# baseline, the install tree itself) would otherwise start a second installer with its own lock,
# a nested install-tree and another full release build, racing this one into /Applications.
main=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
[[ "$(git rev-parse --show-toplevel)" == "$main" ]] || exit 0
root=$PWD
mkdir -p target
lock=target/.install-lock
log=target/install.log
tree=$root/target/install-tree
mode=--install-later
[[ -n "${PILE_INSTALL_DRY:-}" ]] && mode=

# The newest commit asked for; the build loop reads it each time round.
git rev-parse HEAD >target/install-pending

# A lock left by a build that died (a crash, a reboot) doesn't block the next one.
if [[ -f $lock/pid ]] && ! kill -0 "$(cat "$lock/pid")" 2>/dev/null; then
  rm -rf "$lock"
fi
if ! mkdir "$lock" 2>/dev/null; then
  touch "$lock/again"
  exit 0
fi

# While an install builds, every other build of this user's (agents' tests and checks, a cargo
# run in a terminal) drops to low priority, so the install gets the CPU. The app is built exactly
# as before; only the waiting changes. Processes this build started are left as they are.
yield_cpu() {
  local installer=$1
  while kill -0 "$installer" 2>/dev/null; do
    ps -axo pid=,ppid=,nice=,ucomm= | awk -v root="$installer" '
      { parent[$1] = $2; nice[$1] = $3; name[$1] = $4 }
      END {
        for (pid in parent) {
          if (nice[pid] >= 10 || name[pid] !~ /^(rustc|cargo|ld|ld64|cc|clang|build-script-.*)$/) continue
          up = pid
          while (up in parent && up != root && up > 1) up = parent[up]
          if (up != root) print pid
        }
      }' | xargs -n 50 renice 10 -p >/dev/null 2>&1 || true
    sleep 3
  done
}

(
  echo "$BASHPID" >"$lock/pid"
  # $BASHPID is read before `&` forks: in the forked loop it would be the loop's own.
  installer=$BASHPID
  yield_cpu "$installer" &
  trap 'rm -rf "$lock"' EXIT
  while :; do
    rm -f "$lock/again"
    oid=$(cat target/install-pending)
    start=$SECONDS
    echo "== $(date '+%F %T') $(git rev-parse --short "$oid")"
    git worktree prune
    # Hooks off: checking out the build tree mustn't start another install.
    if { [[ -e $tree/.git ]] || git -c core.hooksPath=/dev/null worktree add --detach --force "$tree" "$oid"; } &&
      git -C "$tree" -c core.hooksPath=/dev/null checkout -q --detach --force "$oid" &&
      git -C "$tree" clean -qfdx; then
      CARGO_TARGET_DIR=$root/target-install "$tree/scripts/bundle.sh" $mode || echo "install failed"
    else
      echo "couldn't check out $oid; nothing built"
    fi
    echo "took $(( (SECONDS - start) / 60 ))m $(( (SECONDS - start) % 60 ))s, load $(sysctl -n vm.loadavg | awk '{print $2}')"
    [[ -e $lock/again ]] || break
  done
  # Old builds out, so target/ doesn't fill the disk (scripts/sweep.sh).
  "$root/scripts/sweep.sh" || echo "sweep failed"
) </dev/null >>"$log" 2>&1 &
