"""Sets duckproof beside ruff and pyright on the mutants `mutate.py --tools` made.

Usage: compare.py <results.jsonl>
A tool catches a mistake if it reports something it did not report on the unchanged project.
Where the project's tests were run, only mistakes that broke them are counted.
"""
import collections
import json
import sys

rows = [json.loads(line) for line in open(sys.argv[1])]
have_tests = any(row["killed"] is not None for row in rows)
if have_tests:
    false_alarms = {
        tool: sum(1 for row in rows if row["killed"] is False and caught(row))
        for tool, caught in (
            ("duckproof", lambda r: r["errors"] > 0),
            ("ruff", lambda r: (r["ruff"] or 0) > 0),
            ("pyright", lambda r: (r["pyright"] or 0) > 0),
        )
    }
    rows = [row for row in rows if row["killed"]]

by = collections.OrderedDict()
for row in rows:
    by.setdefault(row["operator"], []).append(row)

header = f"{'mistake':50} {'n':>4} {'duckproof':>9} {'ruff':>5} {'pyright':>8} {'any':>4} {'only duckproof':>14} {'none':>5}"
print(header)
total = collections.Counter()
for operator, group in by.items():
    counts = collections.Counter()
    for row in group:
        ours = row["errors"] > 0
        ruff = (row["ruff"] or 0) > 0
        pyright = (row["pyright"] or 0) > 0
        counts["n"] += 1
        counts["duckproof"] += ours
        counts["ruff"] += ruff
        counts["pyright"] += pyright
        counts["any"] += ours or ruff or pyright
        counts["only"] += ours and not ruff and not pyright
        counts["none"] += not (ours or ruff or pyright)
    total.update(counts)
    print(f"{operator:50} {counts['n']:4} {counts['duckproof']:9} {counts['ruff']:5} {counts['pyright']:8} {counts['any']:4} {counts['only']:14} {counts['none']:5}")
print(f"{'all':50} {total['n']:4} {total['duckproof']:9} {total['ruff']:5} {total['pyright']:8} {total['any']:4} {total['only']:14} {total['none']:5}")
if have_tests:
    print("reported though the tests still pass:", false_alarms)
failed = sum(1 for row in rows if row["ruff"] is None or row["pyright"] is None)
if failed:
    print("runs where a tool gave no result:", failed)
