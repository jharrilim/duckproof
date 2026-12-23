"""duckproof beside pyright and ruff, by kind of mistake, counting only the mistakes that broke the
project's own tests: what each tool caught of those real errors.

Usage: table.py [--with-warnings] RUN.jsonl:BASE ...
Each RUN is the output of `mutate.py --tools` with `--tests` or `--unittest` (the shards of one run
may be given one by one, or joined). BASE is how many warnings duckproof gives the unchanged
project, as for count.py. A tool catches a mistake if it reports something it did not report on the
unchanged project: duckproof an error (or, with `--with-warnings`, also more warnings than BASE,
its cell then saying how many of its catches were errors); pyright an error; ruff a finding that
reports a failure (see `RUFF_FAILURES`). Prints a Markdown table:

| error (total) | duckproof | pyright | ruff |
| --- | --- | --- | --- |
| drop a required argument (53) | 50 (94%) | 50 (94%) | 3 (6%) |
"""
import collections
import json
import sys

errors_only = "--with-warnings" not in sys.argv
# The ruff findings that report something failing: an undefined name (pyflakes' F82x) or what does
# not compile (E9xx). The rest (an unused import or variable, style) only follow from a mistake
# (dropping an argument can leave a variable unused) and do not say what fails.
RUFF_FAILURES = ("F82", "E9")
runs = [arg for arg in sys.argv[1:] if not arg.startswith("--")]

totals = collections.OrderedDict()
caught = collections.defaultdict(collections.Counter)
untested = 0
for arg in runs:
    path, base = arg.rsplit(":", 1)
    base = int(base)
    for line in open(path):
        row = json.loads(line)
        if row["killed"] is None:
            untested += 1
            continue
        if not row["killed"]:
            continue
        kind = row["operator"]
        totals[kind] = totals.get(kind, 0) + 1
        ours = row["errors"] > 0 or (not errors_only and row["warnings"] > base)
        caught[kind]["duckproof"] += ours
        caught[kind]["duckproof errors"] += row["errors"] > 0
        caught[kind]["pyright"] += (row["pyright"] or 0) > 0
        caught[kind]["ruff"] += (row["ruff"] or 0) > 0 and (row["ruff_first"] or "").startswith(RUFF_FAILURES)

if untested:
    sys.exit(f"{untested} mutants were made without the project's tests: run mutate.py with --tests or --unittest")


def cell(count, total, errors=None):
    share = f"{round(100 * count / total)}%" if total else "0%"
    if errors is not None and not errors_only:
        share += f"; {errors} errors"
    return f"{count} ({share})"


print("| error (total) | duckproof | pyright | ruff |")
print("| --- | --- | --- | --- |")
everything = collections.Counter()
for kind in sorted(totals, key=lambda kind: (-totals[kind], kind)):
    total = totals[kind]
    counts = caught[kind]
    everything.update(counts)
    print(f"| {kind} ({total}) | {cell(counts['duckproof'], total, counts['duckproof errors'])} | {cell(counts['pyright'], total)} | {cell(counts['ruff'], total)} |")
total = sum(totals.values())
print(f"| **all** ({total}) | {cell(everything['duckproof'], total, everything['duckproof errors'])} | {cell(everything['pyright'], total)} | {cell(everything['ruff'], total)} |")
