"""For each missed mutant, which missing check would have caught it (an estimate from the source)."""
import ast, json, os, sys, collections
project, results = sys.argv[1].rstrip("/"), sys.argv[2]
rows=[json.loads(l) for l in open(results)]
srcs={}
for d,sub,names in os.walk(project):
    sub[:]=[x for x in sub if x!="__pycache__"]
    for n in names:
        if n.endswith(".py"):
            p=os.path.join(d,n); srcs[os.path.relpath(p,project)]=ast.parse(open(p).read())
top=os.path.basename(project)
# classes: name -> (has outside base, attrs assigned on self anywhere + class-level names)
classes={}
for rel,tree in srcs.items():
    local_classes={n.name for n in ast.walk(tree) if isinstance(n,ast.ClassDef)}
    for n in ast.walk(tree):
        if isinstance(n,ast.ClassDef):
            outside=any(not (isinstance(b,ast.Name) and (b.id in local_classes or b.id=="object")) for b in n.bases) or bool(n.keywords)
            classes[(rel,n.name)]=outside
def enclosing_class(tree,line):
    best=None
    for n in ast.walk(tree):
        if isinstance(n,ast.ClassDef) and n.lineno<=line<=n.end_lineno:
            if best is None or n.lineno>best.lineno: best=n
    return best
def references(name, skip_def):
    count=0
    for rel,tree in srcs.items():
        for n in ast.walk(tree):
            if isinstance(n,ast.Name) and n.id==name and isinstance(n.ctx,ast.Load): count+=1
            elif isinstance(n,ast.ImportFrom) and any(a.name==name for a in n.names): count+=1
            elif isinstance(n,ast.Attribute) and n.attr==name: count+=1
    return count
out=collections.Counter(); total=collections.Counter()
for r in rows:
    if r["errors"] or r["killed"] is False: continue
    op=r["operator"]; total[op]+=1
    tree=srcs[r["file"]]
    if op.startswith("rename a function"):
        out[(op, "name is used elsewhere: undefined-name / failed-import check" if references(r["detail"],True)>0 else "never referenced in the project")]+=1
    elif "attribute read (self)" in op or "__init__" in op:
        c=enclosing_class(tree,r["line"])
        if c is None: out[(op,"not in a class")]+=1
        elif classes.get((r["file"],c.name)): out[(op,"class has a base outside the project: needs stubs")]+=1
        else: out[(op,"project-only class: 'no method ever sets this attribute' check")]+=1
    elif "imported name" in op:
        # is the receiver a project module?
        line=r["text"]
        recv=None
        for n in ast.walk(tree):
            if isinstance(n,ast.Attribute) and n.lineno==r["line"] and n.attr==r["detail"] and isinstance(n.value,ast.Name): recv=n.value.id
        proj=False
        for n in ast.walk(tree):
            if isinstance(n,ast.Import):
                for a in n.names:
                    if (a.asname or a.name.split(".")[0])==recv and a.name.split(".")[0]==top: proj=True
            if isinstance(n,ast.ImportFrom):
                for a in n.names:
                    if (a.asname or a.name)==recv and (n.level>0 or (n.module or "").split(".")[0]==top): proj=True
        out[(op,"receiver is a project module or class: could be checked" if proj else "receiver is from outside the project: needs stubs")]+=1
    else:
        out[(op,"(not analysed)")]+=1
for (op,why),n in sorted(out.items()):
    print(f"{n:3} of {total[op]:3}  {op:48} {why}")
