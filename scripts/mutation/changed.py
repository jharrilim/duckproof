"""The mutants two runs catch differently: E (an error), W (more warnings than BASE) or - (missed).

Usage: changed.py OLD.jsonl NEW.jsonl BASE
BASE is as for count.py. Each line shows the change, the mutant, and what the newer run says.
"""
import json, sys


def load(path, base):
    out = {}
    for line in open(path):
        row = json.loads(line)
        key = (row.get("file"), row.get("line"), row["operator"], row.get("detail"))
        caught = "E" if row["errors"] else ("W" if row["warnings"] > base else "-")
        out[key] = (caught, row.get("first"))
    return out


old_path, new_path, base = sys.argv[1], sys.argv[2], int(sys.argv[3])
old, new = load(old_path, base), load(new_path, base)
for key, (before, _) in old.items():
    after, first = new.get(key, ("?", None))
    if before != after:
        print(f"{before} -> {after}  {key[0]}:{key[1]}  {key[2]} ({key[3]})  | {first or ''}")
