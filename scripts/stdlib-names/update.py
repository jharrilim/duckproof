"""Writes crates/tycheck/recorded/stdlib.txt: the names the standard library really has.

    python3 scripts/stdlib-names/update.py PYTHON...

Give it one interpreter of each version of CPython, 2.7 and 3.4 to the newest: a name is only
certain not to be there if none of them has it. Run it again when typeshed's stubs are updated or a
new version of Python is out.

Typeshed's stubs say what the standard library offers, not all it has. The file adds what they leave
out: for each module and class of theirs that some interpreter has, the names found there that the
stub does not define. Lines are of a module (`m`) or class (`c`), its name, and the names. `*` is for
one that answers to names that cannot be listed. Names that begin with an underscore are left out: nothing is concluded
from one that is missing.
"""
import ast
import concurrent.futures
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
STUBS = ROOT / "crates/tycheck/typeshed/stdlib"
OUT = ROOT / "crates/tycheck/recorded/stdlib.txt"

# They look a name up some other way, in C, so `dir` does not tell.
ANSWERS_ITSELF = {
    "builtins.super", "types.ModuleType", "types.MethodType", "types.GenericAlias",
    "_thread._local", "_threading_local.local", "threading.local", "ctypes.Structure",
    "ctypes.Union", "ctypes.BigEndianStructure", "ctypes.LittleEndianStructure",
    "weakref.ProxyType", "weakref.CallableProxyType", "_weakref.ProxyType",
    "_weakref.CallableProxyType", "types.SimpleNamespace", "argparse.Namespace",
}


def plain(body):
    """What the stub body `body` defines, whatever the version, and the classes in it."""
    names, classes = set(), {}
    for node in body:
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            names.add(node.name)
        elif isinstance(node, ast.ClassDef):
            names.add(node.name)
            classes[node.name] = node
        elif isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
            names.add(node.target.id)
        elif isinstance(node, ast.Assign):
            names.update(t.id for t in node.targets if isinstance(t, ast.Name))
        elif isinstance(node, ast.If):
            for branch in (node.body, node.orelse):
                more, inner = plain(branch)
                names |= more
                classes.update(inner)
    return names, classes


def main():
    listed, defined = {}, {}
    for path in sorted(STUBS.rglob("*.pyi")):
        parts = path.relative_to(STUBS).with_suffix("").parts
        module = ".".join(parts[:-1] if parts[-1] == "__init__" else parts)
        if module.split(".")[0] in ("_typeshed", "test"):
            continue
        names, classes = plain(ast.parse(path.read_text()).body)
        defined[module], listed[module] = names, []
        for name, node in classes.items():
            own, _ = plain(node.body)
            while node.bases and isinstance(node.bases[0], ast.Name) and node.bases[0].id in classes:
                base = classes[node.bases[0].id]
                if base is node:
                    break
                node = base
                own |= plain(node.body)[0]
            defined[f"{module}.{name}"] = own
            listed[module].append(name)

    with tempfile.TemporaryDirectory() as scratch:
        asked = pathlib.Path(scratch, "asked.json")
        asked.write_text(json.dumps(listed))

        def record(numbered):
            index, python = numbered
            out = pathlib.Path(scratch, f"{index}.json")
            subprocess.run(
                [python, "-W", "ignore", str(ROOT / "scripts/stdlib-names/record.py"), str(asked), str(out)],
                check=True, cwd=scratch, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, timeout=300,
            )
            return json.loads(out.read_text())

        with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
            found = list(pool.map(record, enumerate(sys.argv[1:])))

    word = re.compile(r"^[^\W\d]\w*$")
    lines = []
    for kind, letter in (("modules", "m"), ("classes", "c")):
        for name in sorted({name for one in found for name in one[kind]}):
            seen = [one[kind][name] for one in found if name in one[kind]]
            real = set().union(*(one[0] for one in seen))
            if name in ANSWERS_ITSELF or any(one[1] for one in seen):
                lines.append(f"{letter} {name} *")
                continue
            more = sorted(n for n in real - defined[name] if word.match(n))
            lines.append(" ".join([letter, name, *more]))
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_text("\n".join(lines) + "\n")
    print(f"{len(lines)} modules and classes, {OUT.stat().st_size} bytes")


main()
