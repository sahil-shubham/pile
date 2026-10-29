#!/bin/sh
# Checks a pile log folder (read-only) against src/main/PSpec/EditLog.p with PObserve.
#   ./run.sh ~/Projects/journal/.pile/log
# Needs the toolchain from ~/.cache/pile-formal/p (env.sh): p, Java 17, Maven.
set -e
cd "$(dirname "$0")"
. "$HOME/.cache/pile-formal/p/env.sh"
(cd src/main && p compile -pp EditLog.pproj --mode pobserve -o ../../target/pgen >/dev/null && rm -rf PGenerated)
mvn -q compile exec:java -Dexec.args="$1"
