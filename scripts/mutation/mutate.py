"""Injects one mistake at a time into a copy of a project and asks duckproof about each.

Usage: mutate.py <project dir or file> <duckproof binary> [--tests <root> | --unittest <dir> | --pytest <dir>] [--python V] [--per N] [--tools] [--shard I/N]
`--tests` runs toolz's tests (runtests.py beside this script); `--unittest` runs `runtests.py`
in the given directory, a unittest runner as peewee has; `--pytest` runs pytest there. `--shard I/N` makes only every Nth of the
mutants, starting at the Ith (from 0): N runs, each on a copy of its own, make them all between
them, as one run would.
Prints one JSON object per mutant, then nothing else.
"""
import ast, json, os, random, subprocess, sys

project = sys.argv[1].rstrip("/")
duckproof = sys.argv[2]
tests_root = sys.argv[sys.argv.index("--tests") + 1] if "--tests" in sys.argv else None
per = int(sys.argv[sys.argv.index("--per") + 1]) if "--per" in sys.argv else 30
# Also ask ruff and pyright (through `uvx`), counting what each reports that it did not before.
tools = "--tools" in sys.argv
# Also record how the inferred signatures differ from the unchanged project's.
signatures = "--signatures" in sys.argv
SKIP_DIRS = ("tests", "migrations", "__pycache__")

pytest_dir = sys.argv[sys.argv.index("--pytest") + 1] if "--pytest" in sys.argv else None
unittest_dir = sys.argv[sys.argv.index("--unittest") + 1] if "--unittest" in sys.argv else None
# The Python the project's tests run on (`--python 3.12`), for a project that needs an older one.
python = ["--python", sys.argv[sys.argv.index("--python") + 1]] if "--python" in sys.argv else []
files = [project] if os.path.isfile(project) else []
for directory, subdirs, names in os.walk(project):
    subdirs[:] = sorted(d for d in subdirs if d not in SKIP_DIRS)
    files += [os.path.join(directory, n) for n in sorted(names) if n.endswith(".py")]

sources = {path: open(path, encoding="utf-8").read() for path in files}
trees = {path: ast.parse(src) for path, src in sources.items()}

# Project functions by name, to know what a call's callee accepts.
defs = {}
for tree in trees.values():
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            defs.setdefault(node.name, []).append(node)

def callee_def(call):
    func = call.func
    name = func.id if isinstance(func, ast.Name) else func.attr if (
        isinstance(func, ast.Attribute) and isinstance(func.value, ast.Name) and func.value.id == "self") else None
    found = defs.get(name, []) if name else []
    return found[0] if len(found) == 1 else None

def offset(lines, line, col):
    return sum(len(l) for l in lines[: line - 1]) + col

def span(src, lines, node):
    return offset(lines, node.lineno, node.col_offset), offset(lines, node.end_lineno, node.end_col_offset)

mutants = []  # (operator, path, line, start, end, replacement, detail)
for path, tree in trees.items():
    src = sources[path]
    if not src.isascii():
        continue
    lines = src.splitlines(keepends=True)
    imported = {a.asname or a.name.split(".")[0] for n in ast.walk(tree) if isinstance(n, (ast.Import, ast.ImportFrom)) for a in n.names}
    for node in ast.walk(tree):
        if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Load) and not node.attr.startswith("__"):
            s, e = span(src, lines, node)
            receiver = node.value.id if isinstance(node.value, ast.Name) else None
            kind = "self" if receiver == "self" else "imported name" if receiver in imported else "other"
            mutants.append((f"misspell an attribute read ({kind})", path, node.lineno, e - len(node.attr), e, node.attr + "_x", node.attr))
        if isinstance(node, ast.FunctionDef) and not node.name.startswith("__") and not node.name.startswith("test"):
            s = offset(lines, node.lineno, node.col_offset) + len("def ")
            if src[s : s + len(node.name)] == node.name:
                mutants.append(("rename a function where it is defined", path, node.lineno, s, s + len(node.name), node.name + "_x", node.name))
        if isinstance(node, ast.FunctionDef) and node.name == "__init__":
            for stmt in ast.walk(node):
                if isinstance(stmt, ast.Attribute) and isinstance(stmt.ctx, ast.Store) and isinstance(stmt.value, ast.Name) and stmt.value.id == "self":
                    s, e = span(src, lines, stmt)
                    mutants.append(("misspell an attribute where `__init__` sets it", path, stmt.lineno, e - len(stmt.attr), e, stmt.attr + "_x", stmt.attr))
        if isinstance(node, ast.Call):
            target = callee_def(node)
            if target is None or any(isinstance(a, ast.Starred) for a in node.args) or any(k.arg is None for k in node.keywords):
                continue
            takes_any = target.args.vararg is not None
            takes_kw = target.args.kwarg is not None
            args = node.args
            s, e = span(src, lines, node)
            if args and not takes_any:
                a_s, a_e = span(src, lines, args[-1])
                start = span(src, lines, args[-2])[1] if len(args) > 1 else a_s
                # Only when dropping it leaves a required parameter unfilled is it certainly wrong.
                required = len(target.args.args) - len(target.args.defaults) - (1 if isinstance(node.func, ast.Attribute) else 0)
                if len(args) - 1 < required and not node.keywords:
                    mutants.append(("drop a required argument", path, node.lineno, start, a_e, "", target.name))
            if not takes_any and not node.keywords:
                total = len(target.args.args) - (1 if isinstance(node.func, ast.Attribute) else 0)
                if len(args) >= total:
                    mutants.append(("pass one argument too many", path, node.lineno, e - 1, e - 1, (", " if args else "") + "None", target.name))
            if args:
                a_s, a_e = span(src, lines, args[0])
                if src[a_s:a_e] != "None":
                    mutants.append(("pass `None` for the first argument", path, node.lineno, a_s, a_e, "None", target.name))
            if len(args) >= 2:
                (a_s, a_e), (b_s, b_e) = span(src, lines, args[0]), span(src, lines, args[1])
                if src[a_s:a_e] != src[b_s:b_e]:
                    mutants.append(("swap the first two arguments", path, node.lineno, a_s, b_e, src[b_s:b_e] + src[a_e:b_s] + src[a_s:a_e], target.name))
            if node.keywords and not takes_kw:
                k = node.keywords[0]
                k_s = offset(lines, k.lineno, k.col_offset)
                mutants.append(("misspell a keyword argument", path, node.lineno, k_s, k_s + len(k.arg), k.arg + "_x", target.name))

random.seed(20261130)
by_operator = {}
for mutant in mutants:
    by_operator.setdefault(mutant[0], []).append(mutant)
chosen = []
for operator in sorted(by_operator):
    pool = by_operator[operator]
    random.shuffle(pool)
    chosen += pool[:per]
if "--shard" in sys.argv:
    index, count = map(int, sys.argv[sys.argv.index("--shard") + 1].split("/"))
    chosen = chosen[index::count]

def check():
    result = subprocess.run([duckproof, "check", project, "--output-format", "json"], capture_output=True, text=True, timeout=60)
    try:
        report = json.loads(result.stdout)
    except json.JSONDecodeError:
        return None
    return report["diagnostics"]

def run_unittest():
    """The tests that fail, as unittest names them; one entry for a run that did not finish."""
    try:
        result = subprocess.run(["uv", "run", "--no-project", *python, "python", "-B", "runtests.py"], cwd=unittest_dir,
                                capture_output=True, text=True, timeout=180)
    except subprocess.TimeoutExpired:
        return {"did not finish"}
    output = result.stdout + result.stderr
    failing = {line for line in output.splitlines() if line.startswith(("FAIL: ", "ERROR: "))}
    if "\nRan " not in output:
        failing.add("did not run")
    return failing

def run_pytest():
    """The tests that fail, as pytest names them; one entry for a run that did not finish."""
    try:
        result = subprocess.run(["uv", "run", "--no-project", *python, "--with", "pytest", "python", "-B", "-m", "pytest",
                                 "-q", "-p", "no:cacheprovider", "--tb=no", "-rfE"],
                                cwd=pytest_dir, capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return {"did not finish"}
    # Without why each failed, which may hold an address that differs from run to run.
    failing = {line.split(" - ")[0] for line in result.stdout.splitlines() if line.startswith(("FAILED ", "ERROR "))}
    if result.returncode not in (0, 1):
        failing.add("did not run")
    return failing

def run_tests():
    if pytest_dir:
        return run_pytest()
    if unittest_dir:
        return run_unittest()
    # `-B`: no bytecode cache. Two mutants of one file made within a second can have the same
    # size and time, and Python would then run the first one's cached code for the second.
    result = subprocess.run(["uv", "run", "--no-project", "python", "-I", "-B", os.path.join(os.path.dirname(__file__), "runtests.py"), tests_root],
                            capture_output=True, text=True, timeout=120)
    first = result.stdout.splitlines()[0] if result.stdout else ""
    return set(first.removeprefix("FAIL ").split(" | ")) if first.startswith("FAIL") else set()

def ruff():
    result = subprocess.run(["uvx", "ruff", "check", "--isolated", "--output-format", "json", project],
                            capture_output=True, text=True, timeout=120)
    try:
        found = json.loads(result.stdout)
    except json.JSONDecodeError:
        return None
    return {(d["filename"], d["location"]["row"], d["code"], d["message"]) for d in found}

def pyright():
    result = subprocess.run(["uvx", "pyright", "--outputjson", project], capture_output=True, text=True, timeout=300)
    try:
        found = json.loads(result.stdout)["generalDiagnostics"]
    except (json.JSONDecodeError, KeyError):
        return None
    return {(d["file"], d["range"]["start"]["line"], d.get("rule"), d["message"]) for d in found if d["severity"] == "error"}

def inferred():
    """Every function's inferred signature, by file and qualified name."""
    result = subprocess.run([duckproof, "signatures", project, "--output-format", "json"], capture_output=True, text=True, timeout=60)
    try:
        found = json.loads(result.stdout)["signatures"]
    except (json.JSONDecodeError, KeyError):
        return None
    table = {}
    for entry in found:
        # A name defined twice in a file (an overload, a redefinition) keeps both.
        table.setdefault((entry["file"], entry["name"]), []).append(entry["signature"])
    return table

baseline_signatures = inferred() if signatures else None
have_tests = bool(tests_root or unittest_dir or pytest_dir)
baseline_tests = run_tests() if have_tests else set()
baseline_ruff = ruff() if tools else None
baseline_pyright = pyright() if tools else None
for operator, path, line, start, end, replacement, detail in chosen:
    src = sources[path]
    mutated = src[:start] + replacement + src[end:]
    try:
        ast.parse(mutated)
    except SyntaxError:
        continue
    with open(path, "w", encoding="utf-8") as f:
        f.write(mutated)
    try:
        diagnostics = check()
        killed = None
        if have_tests:
            killed = bool(run_tests() - baseline_tests)
        changed = None
        if signatures:
            now = inferred()
            if now is not None:
                changed = []
                for key in sorted(set(now) | set(baseline_signatures)):
                    before, after = baseline_signatures.get(key), now.get(key)
                    if before != after:
                        changed.append({"name": key[1], "before": before and before[0], "after": after and after[0]})
        new_ruff = new_pyright = None
        if tools:
            found = ruff()
            new_ruff = sorted(found - baseline_ruff) if found is not None else None
            found = pyright()
            new_pyright = sorted(found - baseline_pyright, key=str) if found is not None else None
    finally:
        with open(path, "w", encoding="utf-8") as f:
            f.write(src)
    errors = [d for d in (diagnostics or []) if d["severity"] == "error"]
    print(json.dumps({
        "operator": operator, "file": os.path.relpath(path, project) if os.path.isdir(project) else os.path.basename(path), "line": line, "detail": detail,
        # What the mistake puts in place of the characters from one place to another.
        "cut": [start, end, replacement],
        "errors": len(errors), "warnings": sum(1 for d in (diagnostics or []) if d["severity"] == "warning"),
        "first": (errors[0]["code"] + ": " + errors[0]["message"])[:160] if errors else None,
        "crashed": diagnostics is None, "killed": killed,
        "signatures_changed": None if changed is None else len(changed),
        "signature_changes": None if changed is None else changed[:4],
        "ruff": None if new_ruff is None else len(new_ruff),
        "ruff_first": (new_ruff[0][2] + ": " + new_ruff[0][3])[:120] if new_ruff else None,
        "pyright": None if new_pyright is None else len(new_pyright),
        "pyright_first": (str(new_pyright[0][2]) + ": " + new_pyright[0][3])[:120] if new_pyright else None,
        "text": src.splitlines()[line - 1].strip()[:100],
    }), flush=True)
