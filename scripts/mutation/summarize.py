import json, sys, collections
rows=[json.loads(l) for l in open(sys.argv[1])]
have_tests = any(r["killed"] is not None for r in rows)
print(f"{len(rows)} mutants; crashed: {sum(r['crashed'] for r in rows)}")
by=collections.OrderedDict()
for r in rows: by.setdefault(r["operator"],[]).append(r)
tot=[0,0,0,0]
print(f"{'operator':52} {'n':>3} {'caught':>6} " + (f"{'broke tests':>11} {'caught of those':>15}" if have_tests else ""))
for op,rs in by.items():
    n=len(rs); c=sum(1 for r in rs if r["errors"]>0)
    line=f"{op:52} {n:3} {c:6} "
    if have_tests:
        k=[r for r in rs if r["killed"]]; ck=sum(1 for r in k if r["errors"]>0)
        line+=f"{len(k):11} {ck:15}"
        tot[2]+=len(k); tot[3]+=ck
    tot[0]+=n; tot[1]+=c
    print(line)
print(f"{'total':52} {tot[0]:3} {tot[1]:6} " + (f"{tot[2]:11} {tot[3]:15}" if have_tests else ""))
if have_tests:
    fp=[r for r in rows if r["errors"]>0 and r["killed"] is False]
    print("caught but tests still pass:", len(fp))
    for r in fp[:8]: print("   ", r["operator"], "|", r["file"], r["line"], "|", r["text"][:60], "|", (r["first"] or "")[:90])
