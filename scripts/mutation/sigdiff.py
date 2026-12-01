"""How often a mistake changes an inferred signature, set beside what the tools reported.
Usage: sigdiff.py <tools results.jsonl> <signature results.jsonl>"""
import collections, json, sys
tools=[json.loads(l) for l in open(sys.argv[1])]
sigs=[json.loads(l) for l in open(sys.argv[2])]
assert len(tools)==len(sigs) and all((a["operator"],a["line"],a["detail"])==(b["operator"],b["line"],b["detail"]) for a,b in zip(tools,sigs))
have_tests=any(t["killed"] is not None for t in tools)
by=collections.OrderedDict()
tot=collections.Counter()
print(f"{'mistake':50} {'n':>4} {'reported by a tool':>18} {'by none':>8} {'of those, signature changed':>28} {'sig changed, all':>17}")
for t,s in zip(tools,sigs):
    if have_tests and not t["killed"]: continue
    c=by.setdefault(t["operator"],collections.Counter())
    reported=s["errors"]>0 or (t.get("ruff") or 0)>0 or (t.get("pyright") or 0)>0
    changed=(s["signatures_changed"] or 0)>0
    c["n"]+=1; c["reported"]+=reported; c["none"]+=not reported; c["none_changed"]+=(not reported) and changed; c["changed"]+=changed
for op,c in by.items():
    tot.update(c)
    print(f"{op:50} {c['n']:4} {c['reported']:18} {c['none']:8} {c['none_changed']:28} {c['changed']:17}")
print(f"{'all':50} {tot['n']:4} {tot['reported']:18} {tot['none']:8} {tot['none_changed']:28} {tot['changed']:17}")
if have_tests:
    harmless=[(t,s) for t,s in zip(tools,sigs) if t["killed"] is False]
    print("mistakes that broke no test:", len(harmless), "| signature changed:", sum(1 for t,s in harmless if (s["signatures_changed"] or 0)>0))
