#!/bin/bash
# The yardsticks: real projects that work. A change should find nothing new in them (a new
# finding there is a false one), and they are what the checker is timed on.
#
# Usage: YARDSTICKS=<dir> yardsticks.sh findings DUCKPROOF OUTDIR   each project's findings, a file each
#        yardsticks.sh compare OLDDIR NEWDIR                         what differs between two runs
#        YARDSTICKS=<dir> yardsticks.sh time DUCKPROOF...            how long each project takes
#
# YARDSTICKS is the directory the projects are in, each under the name below: toolz, peewee, rich,
# django-realworld-example-app, bottle (0.12), flask, django (the source of Django 1.10.5) and
# ansible (the source of Ansible 1.9.6). Each is checked from its own directory, as
# `duckproof check TARGET`, for at most 300 seconds.
set -euo pipefail
needs_root() { root=${YARDSTICKS:?set YARDSTICKS to the directory that holds the projects}; }

# name, directory under $root, what is checked there
projects=(
  "toolz toolz ."
  "peewee peewee ."
  "rich rich ."
  "conduit django-realworld-example-app ."
  "bottle bottle ."
  "flask flask ."
  "django django django"
  "ansible ansible/lib ansible"
)

now() { perl -MTime::HiRes=time -e 'printf "%.2f", time'; }

case "${1:-}" in
  findings)
    needs_root
    bin=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); out=$3
    mkdir -p "$out"
    for spec in "${projects[@]}"; do
      read -r name dir target <<< "$spec"
      (cd "$root/$dir" && perl -e 'alarm 300; exec @ARGV' "$bin" check "$target" \
        --output-format concise 2>/dev/null | grep -E "(error|warning)\[" || true) > "$out/$name.txt"
      printf '%-8s %s\n' "$name" "$(wc -l < "$out/$name.txt" | tr -d ' ')"
    done
    ;;
  compare)
    old=$2; new=$3; same=true
    for file in "$old"/*.txt; do
      name=$(basename "$file")
      if ! diff <(sort "$file") <(sort "$new/$name") > /dev/null; then
        same=false
        echo "== $name"
        diff <(sort "$file") <(sort "$new/$name") || true
      fi
    done
    $same && echo "no differences"
    ;;
  time)
    needs_root
    shift
    for given in "$@"; do
      bin=$(cd "$(dirname "$given")" && pwd)/$(basename "$given")
      echo "== $given"
      for spec in "${projects[@]}"; do
        read -r name dir target <<< "$spec"
        start=$(now)
        (cd "$root/$dir" && "$bin" check "$target" > /dev/null 2>&1) || true
        end=$(now)
        printf '%-8s %.2f\n' "$name" "$(echo "$end - $start" | bc)"
      done
    done
    ;;
  *)
    sed -n '2,/^set /{/^#/p;}' "$0" >&2
    exit 2
    ;;
esac
