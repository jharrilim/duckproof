#!/bin/bash
# Samples one run of duckproof with macOS's `sample`, once a millisecond, until it exits.
#
# Usage: scripts/profile/sample.sh DUCKPROOF DIR TARGET SECONDS OUT
#   runs `DUCKPROOF check TARGET` from DIR and writes the report to OUT. SECONDS is how long to
#   sample for at most; give a little more than the run takes.
#
# Build the binary with line tables, apart from the usual build, so that symbols are named:
#   CARGO_TARGET_DIR=<dir> CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release
# Then read the report with scripts/profile/tree.py.
set -u
bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
out=$(cd "$(dirname "$5")" && pwd)/$(basename "$5")
cd "$2"
"$bin" check "$3" > /dev/null 2>&1 &
pid=$!
sample "$pid" "$4" 1 -mayDie -file "$out" > /dev/null 2>&1
wait "$pid"
echo "sampled into $out"
