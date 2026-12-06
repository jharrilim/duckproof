#!/bin/bash
# The mutation numbers the docs' Coverage pages report each round, in parallel (parallel.py).
#
# Usage: MUTANTS=<dir> rounds.sh quick|full DUCKPROOF TAG [OLDTAG]
#   quick  every mutant with its file alone (under a minute), and peewee's 68 (peewee-68.txt)
#          with its tests (about 5 minutes on 8 cores: each runs peewee's tests): before a
#          commit. While tracing one mutant, check that one alone.
#   full   every mutant with its file alone, and every peewee mutant with its tests (over four
#          times the quick round's 68): once a round, for the numbers
# MUTANTS holds a copy of each project: toolz/ (the repository, package in toolz/toolz),
# peewee/ (the repository, with its tests), bottle/ (with bottle.py) and flask/ (the repository,
# package in flask/flask). Each run is written there as <project>-TAG-raw.jsonl, and the run with
# peewee's tests as peewee-TAGroot-raw.jsonl (full) or peewee-TAG68-raw.jsonl (quick). With
# OLDTAG, each is set beside that earlier run's, with the mutants caught differently. A run with
# the tests lists only what is new against the unchanged tree, so any warning there counts.
# Run one at a time: two runs compete for the cores and memory. Time projects separately.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mode=$1; bin=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); tag=$3; old=${4:-}
: "${MUTANTS:?set MUTANTS to the directory that holds the copies of the projects}"
cd "$MUTANTS"
py() { uv run --no-project python -I "$@"; }

# How many warnings the unchanged project has: a mutant is caught by warnings only beyond those.
baseline() {
  "$bin" check "$1" --output-format json 2>/dev/null |
    py -c 'import json, sys; print(sum(d["severity"] == "warning" for d in json.load(sys.stdin)["diagnostics"]))'
}

report() {  # report RUN BASE
  py "$here/count.py" "$1-$tag-raw.jsonl:$2" | head -1
  if [ -n "$old" ] && [ -f "$1-$old-raw.jsonl" ]; then
    py "$here/count.py" "$1-$old-raw.jsonl:$2" | head -1
    py "$here/changed.py" "$1-$old-raw.jsonl" "$1-$tag-raw.jsonl" "$2"
  fi
}

for spec in "toolz toolz" "peewee peewee/peewee.py" "bottle bottle/bottle.py" "flask flask/flask"; do
  set -- $spec
  py "$here/parallel.py" file "$2" "$bin" > "$1-$tag-raw.jsonl" 2>/dev/null
  report "$1" "$(baseline "$2")"
done

if [ "$mode" = quick ]; then
  py "$here/parallel.py" root peewee/peewee.py "$bin" peewee --only "$here/peewee-68.txt" > "peewee-${tag}68-raw.jsonl" 2>/dev/null
  py "$here/count.py" "peewee-${tag}68-raw.jsonl:0" | head -1
  if [ -n "$old" ] && [ -f "peewee-${old}68-raw.jsonl" ]; then
    py "$here/changed.py" "peewee-${old}68-raw.jsonl" "peewee-${tag}68-raw.jsonl" 0
  fi
else
  py "$here/parallel.py" root peewee/peewee.py "$bin" peewee > "peewee-${tag}root-raw.jsonl" 2>/dev/null
  tag=${tag}root
  if [ -n "$old" ]; then old=${old}root; fi
  report peewee 0
fi
