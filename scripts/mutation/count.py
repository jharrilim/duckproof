"""How many mutants each run caught, by kind of mistake: with an error, or else with more warnings
than BASE.

Usage: count.py RUN.jsonl:BASE ...
For a run of `parallel.py file` (or `mutate.py`), BASE is how many warnings the unchanged project
has. For `parallel.py root` the rows are already what is new, so BASE is 0.
"""
import collections, json, sys

for arg in sys.argv[1:]:
    path, base = arg.rsplit(":", 1)
    rows = [json.loads(line) for line in open(path)]
    errors, warnings = collections.Counter(), collections.Counter()
    for row in rows:
        kind = row["operator"][:45]
        if row["errors"]:
            errors[kind] += 1
        elif row["warnings"] > int(base):
            warnings[kind] += 1
    caught = sum(errors.values()) + sum(warnings.values())
    print(f"{path}: {len(rows)} mutants, {caught} caught: {sum(errors.values())} with errors, "
          f"{sum(warnings.values())} with warnings only")
    for kind in sorted(set(errors) | set(warnings)):
        print(f"    {kind:45} {errors[kind]:4} {warnings[kind]:4}")
