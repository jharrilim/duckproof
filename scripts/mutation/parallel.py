"""The mutants mutate.py makes, checked in parallel. Each worker has its own copy of the tree,
so a project's files are never mutated in place, where a stopped run could leave a mistake.
Gives what a serial run gives, row for row, in the same order.

Usage, from the directory that holds the projects' copies (PROJECT and ROOT are relative to it):
  parallel.py file PROJECT DUCKPROOF [options]       PROJECT checked alone, as mutate.py checks it
                                                     (without its --tests, --tools or --signatures)
  parallel.py root PROJECT DUCKPROOF ROOT [options]  ROOT checked as the project, PROJECT inside it:
                                                     what the rest of ROOT (its tests) adds by
                                                     calling into PROJECT. Each row counts the
                                                     diagnostics that are new against unchanged ROOT.
Options:
  --jobs N           workers (default: the number of cores)
  --only FILE        just the mutants listed, one per line as `operator | line | detail | ...`
                     (the operator may be cut short; lines starting with `#` are skipped)
  --uncaught RAW     just the mutants not caught with an error in RAW (an earlier run's output)
Prints one JSON object per mutant, in mutate.py's order; progress goes to stderr.
"""
import ast, concurrent.futures, json, os, queue, shutil, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]

def option(name, default=None):
    if name in args:
        i = args.index(name)
        value = args[i + 1]
        del args[i:i + 2]
        return value
    return default

jobs = int(option("--jobs", os.cpu_count()))
only_file = option("--only")
uncaught_raw = option("--uncaught")
mode, project, duckproof = args[0], args[1].rstrip("/"), os.path.abspath(args[2])
root = args[3].rstrip("/") if mode == "root" else None

# The same mutants, chosen the same way: mutate.py's own code, up to where it checks them.
src = open(os.path.join(here, "mutate.py")).read()
ns = {"__name__": "gen", "__file__": os.path.join(here, "mutate.py")}
sys.argv = ["mutate.py", project, duckproof]
exec(src[: src.index("def check():")], ns)
chosen, sources = ns["chosen"], ns["sources"]

def key(operator, line, detail):
    return (operator[:30].strip(), int(line), detail.strip())

if only_file:
    wanted = set()
    for row in open(only_file):
        if row.startswith("#"):
            continue
        parts = [p.strip() for p in row.split("|")]
        if len(parts) >= 3:
            wanted.add(key(parts[0], parts[1], parts[2]))
    chosen = [m for m in chosen if key(m[0], m[2], m[6]) in wanted]
if uncaught_raw:
    caught = set()
    for row in open(uncaught_raw):
        r = json.loads(row)
        if r["errors"]:
            caught.add(key(r["operator"], r["line"], r["detail"]))
    chosen = [m for m in chosen if key(m[0], m[2], m[6]) not in caught]

# Each worker's copy: the top directory the checked tree is in, at the same relative path.
top = (root or project).split("/")[0]
scratch = tempfile.mkdtemp(prefix="duckproof-mutants-")
workers = queue.Queue()
for i in range(jobs):
    work = os.path.join(scratch, f"w{i}")
    shutil.copytree(top, os.path.join(work, top), ignore=shutil.ignore_patterns("__pycache__", ".git"))
    workers.put(work)

def check(work):
    """mutate.py's check (file mode), or mutate_root.py's (root mode), in a worker's copy."""
    try:
        if mode == "file":
            result = subprocess.run([duckproof, "check", project, "--output-format", "json"], cwd=work,
                                    capture_output=True, text=True, timeout=600)
        else:
            result = subprocess.run([duckproof, "check", ".", "--output-format", "json"],
                                    cwd=os.path.join(work, root), capture_output=True, text=True, timeout=600)
        report = json.loads(result.stdout)
    except (subprocess.TimeoutExpired, json.JSONDecodeError):
        return None
    if mode == "file":
        return report["diagnostics"]
    return {(d.get("file") or d.get("path"), json.dumps(d.get("span") or d.get("range") or d.get("line")),
             d["code"], d["message"], d["severity"]) for d in report["diagnostics"]}

base = None
if mode == "root":
    work = workers.get()
    base = check(work)
    workers.put(work)

def run(mutant):
    operator, path, line, start, end, replacement, detail = mutant
    original = sources[path]
    mutated = original[:start] + replacement + original[end:]
    if mode == "file":
        # As mutate.py: a mutant that does not parse is not one.
        try:
            ast.parse(mutated)
        except SyntaxError:
            return None
    work = workers.get()
    target = os.path.join(work, path)
    try:
        with open(target, "w", encoding="utf-8") as f:
            f.write(mutated)
        found = check(work)
    finally:
        with open(target, "w", encoding="utf-8") as f:
            f.write(original)
        workers.put(work)
    if mode == "file":
        errors = [d for d in (found or []) if d["severity"] == "error"]
        return {
            "operator": operator,
            "file": os.path.relpath(path, project) if os.path.isdir(project) else os.path.basename(path),
            "line": line, "detail": detail,
            "errors": len(errors), "warnings": sum(1 for d in (found or []) if d["severity"] == "warning"),
            "first": (errors[0]["code"] + ": " + errors[0]["message"])[:160] if errors else None,
            "crashed": found is None, "killed": None,
            "text": original.splitlines()[line - 1].strip()[:100],
        }
    new = [] if found is None else sorted(found - base)
    return {"operator": operator, "file": os.path.basename(path), "line": line, "detail": detail,
            "crashed": found is None,
            "errors": sum(d[4] == "error" for d in new), "warnings": sum(d[4] == "warning" for d in new),
            "first": f"{new[0][2]}: {new[0][3]}" if new else None}

started = time.time()
try:
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        futures = [pool.submit(run, m) for m in chosen]
        done = 0
        for future in concurrent.futures.as_completed(futures):
            done += 1
            if done % 25 == 0 or done == len(futures):
                print(f"{done}/{len(futures)} in {time.time() - started:.0f}s", file=sys.stderr, flush=True)
        for future in futures:
            row = future.result()
            if row is not None:
                print(json.dumps(row), flush=True)
finally:
    shutil.rmtree(scratch, ignore_errors=True)
