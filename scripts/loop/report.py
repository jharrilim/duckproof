"""What the gate found of a commit, for choosing what to work on and for the comparison page.

Usage: report.py WORK misses [COMMIT]          the mistakes in toolz and peewee not caught, by kind
       report.py WORK rows PROJECT [COMMIT]    one project's results, as `scripts/mutation/table.py` reads
WORK is the directory `gate.py` was given; COMMIT (HEAD if not given) is one it has judged.
"""
import collections
import json
import pathlib
import sys

# Run with `-I`, Python does not look beside the script.
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import gate

if len(sys.argv) < 3 or sys.argv[2] not in ("misses", "rows"):
    sys.exit(__doc__)
work, what, rest = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2], sys.argv[3:]
project = rest.pop(0) if what == "rows" else None
kept = work / "results" / gate.made_of() / gate.git("rev-parse", rest[0] if rest else "HEAD")


def answers(name):
    path = kept / f"planted-{name}.json"
    if not path.exists():
        sys.exit(f"the gate has not judged this commit: {path} is not there")
    return zip(gate.planted_in(name), json.loads(path.read_text())["mistakes"])


if what == "rows":
    for mistake, answer in answers(project):
        first = answer["new"][0]["shown"] if answer["new"] else None
        print(json.dumps({**mistake, "errors": len(answer["new"]), "warnings": 0, "first": first}))
else:
    missed = collections.defaultdict(list)
    for name in gate.TUNED:
        for mistake, answer in answers(name):
            if mistake["killed"] and not answer["new"]:
                also = "pyright" if mistake["pyright"] else ""
                missed[mistake["operator"]].append(f"  {name} {mistake['file']}:{mistake['line']}  {mistake['detail']}  {mistake['text']}  {also}")
    for operator, listed in sorted(missed.items(), key=lambda item: -len(item[1])):
        print(f"{operator} ({len(listed)})", *listed, sep="\n")
