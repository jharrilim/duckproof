"""Runs fixtures in real Python and checks what the checker said about them.

Driven by `tests/ground_truth.rs`, which sends on stdin a JSON list of

    {"path": ..., "reveals": [{"line": n, "type": "..."}], "errors": [n, ...]}

one entry per fixture: the type the checker revealed on each line, and the lines it reported an
error on. Each fixture is run with `reveal_type` defined to compare the value it is given with
the type revealed on that line. Printed on stdout, as JSON: the places they disagree, and how
many of the checker's claims Python got as far as seeing.

Two things can be wrong:

- a revealed type that does not admit the value Python has there;
- an error on a statement that runs without raising, however the fixture's `unknown_*` names
  are set.

Names starting with `unknown_` stand for values the checker cannot know. Each fixture is run
twice, with all of them true and all of them false, so both ways through an `if unknown_flag:`
are seen.

Fixtures also use things they never define, to stand for code the checker cannot see: a module
that does not exist (`import framework`), a name nothing binds (`register(handler)`). The
checker claims nothing about what such code does, so any behaviour will do for running the
fixture; here they are objects that accept whatever is done with them and do nothing.
"""

import ast
import builtins
import contextlib
import importlib.abc
import importlib.machinery
import io
import json
import re
import signal
import sys
import types

SECONDS_PER_RUN = 2


# --- The types the checker prints -------------------------------------------------------------


def split_top(text, separator):
    """Splits on `separator` where it is not inside brackets, parentheses or a string."""
    parts, depth, start, i = [], 0, 0, 0
    while i < len(text):
        char = text[i]
        if char == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
        elif char in "[(":
            depth += 1
        elif char in "])":
            depth -= 1
        elif depth == 0 and text.startswith(separator, i):
            parts.append(text[start:i])
            i += len(separator)
            start = i
            continue
        i += 1
    parts.append(text[start:])
    return [part.strip() for part in parts]


def inside(text, name):
    """The `X` of `name[X]`, or None."""
    if text.startswith(name + "[") and text.endswith("]"):
        return text[len(name) + 1 : -1]
    return None


def admits(shown, value):
    """Whether a value of the type the checker printed as `shown` can be `value`."""
    # `(a) -> X | Y` reads as two members, a function and `Y`; a function value is admitted by
    # the first either way.
    members = split_top(shown, " | ")
    if len(members) > 1:
        return any(admits(member, value) for member in members)
    return admits_one(shown, value)


def admits_one(shown, value):
    if shown in ("Unknown", "Error", "super", "object"):
        return True
    if shown == "None":
        return value is None
    if shown == "int":
        return isinstance(value, int)
    if shown == "float":
        return isinstance(value, float)
    if shown == "str":
        return isinstance(value, str)
    if shown == "bool":
        return isinstance(value, bool)
    if shown == "Never":
        return False
    if shown.startswith("("):
        return callable(value)
    if shown.startswith(("Callable[", "Protocol[", "Iterable[", "staticmethod[", "classmethod[", "property[")):
        # What a parameter must provide, or an iterator: not something to compare a value with.
        return True

    literal = inside(shown, "Literal")
    if literal is not None:
        expected = ast.literal_eval(literal)
        return type(value) is type(expected) and value == expected
    element = inside(shown, "list")
    if element is not None:
        return isinstance(value, list) and all_admit(element, value)
    element = inside(shown, "set")
    if element is not None:
        return isinstance(value, (set, frozenset)) and all_admit(element, value)
    entry = inside(shown, "dict")
    if entry is not None:
        key, held = split_top(entry, ", ")
        return (
            isinstance(value, dict)
            and all_admit(key, value.keys())
            and all_admit(held, value.values())
        )
    items = inside(shown, "tuple")
    if items is not None:
        expected = [] if items == "()" else split_top(items, ", ")
        return (
            isinstance(value, tuple)
            and len(value) == len(expected)
            and all(admits(item, part) for item, part in zip(expected, value))
        )
    for view in ("dict_keys", "dict_values", "dict_items"):
        if inside(shown, view) is not None:
            return type(value).__name__ == view
    if inside(shown, "type") is not None:
        return isinstance(value, type)
    if inside(shown, "module") is not None:
        return isinstance(value, types.ModuleType)
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", shown):
        return any(cls.__name__ == shown for cls in type(value).__mro__)
    raise ValueError(f"a type the harness cannot read: {shown!r}")


def all_admit(element, values):
    # `Never`: nothing has been seen to be put in. The checker does not claim it is empty.
    return element == "Never" or all(admits(element, value) for value in values)


def describe(value):
    text = repr(value)
    return f"{type(value).__name__} {text if len(text) <= 80 else text[:77] + '...'}"


# --- Standing in for code the fixture does not have -------------------------------------------


class Opaque:
    """Something from code that is not there: it can be called, subclassed, read from, looped
    over and used in a `with`, and does nothing."""

    def __init__(self, *args, **kwargs):
        pass

    def __call__(self, *args, **kwargs):
        return Opaque()

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        return Opaque()

    def __getitem__(self, key):
        return Opaque()

    def __iter__(self):
        return iter(())

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def stand_in(name):
    """A class for a name written like one (it may be inherited from), else an object."""
    return type(name, (Opaque,), {}) if name[:1].isupper() else Opaque()


class MissingModules(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    """Makes a module that cannot be found importable, with a stand-in for every attribute."""

    def find_spec(self, name, path, target=None):
        return importlib.machinery.ModuleSpec(name, self, is_package=True)

    def create_module(self, spec):
        module = types.ModuleType(spec.name)
        module.__getattr__ = stand_in
        return module

    def exec_module(self, module):
        pass


def unbound_names(tree):
    """Names the fixture reads that nothing in it binds and Python does not provide."""
    read, bound = set(), set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Name):
            (read if isinstance(node.ctx, ast.Load) else bound).add(node.id)
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            bound.add(node.name)
        elif isinstance(node, ast.arg):
            bound.add(node.arg)
        elif isinstance(node, ast.alias):
            bound.add((node.asname or node.name).split(".")[0])
        elif isinstance(node, ast.ExceptHandler) and node.name:
            bound.add(node.name)
    return {name for name in read - bound if not hasattr(builtins, name)}


# --- Running a fixture ------------------------------------------------------------------------


class TookTooLong(Exception):
    pass


def out_of_time(signum, frame):
    raise TookTooLong()


def run(path, source, revealed, flagged, flag, problems, seen):
    """Runs the fixture once. Returns the first lines of the statements that ran, and of those
    that raised.

    A statement that raises ends a Python program. The checker carries on past one it has
    reported an error on, so the run does too, to see what comes after. Past one it did not
    report (it does not claim to find every error), or one that does not finish, there is
    nothing more Python can say about this run.
    """

    def reveal_type(value):
        line = sys._getframe(1).f_lineno
        shown = revealed.get(line)
        if shown is not None:
            seen.add(line)
        if shown is not None and not admits(shown, value):
            problem = {
                "path": path,
                "line": line,
                "kind": "wrong type",
                "checker": shown,
                "python": describe(value),
            }
            # Once per line: the same line may be reached many times, with different values.
            if not any(p["path"] == path and p["line"] == line for p in problems):
                problems.append(problem)
        return value

    tree = ast.parse(source)
    scope = {name: stand_in(name) for name in unbound_names(tree)}
    scope.update({"__name__": "__main__", "reveal_type": reveal_type})
    for name in set(re.findall(r"\bunknown_\w+", source)):
        scope[name] = flag
    ran, raised = set(), set()
    for statement in tree.body:
        code = compile(ast.Module([statement], []), path, "exec")
        ran.add(statement.lineno)
        try:
            exec(code, scope)
        except TookTooLong:
            break
        except BaseException:
            raised.add(statement.lineno)
            last = statement.end_lineno or statement.lineno
            if not any(statement.lineno <= line <= last for line in flagged):
                break
    return ran, raised


def check(entry, problems, counts):
    path = entry["path"]
    with open(path, encoding="utf-8") as file:
        source = file.read()
    revealed = {reveal["line"]: reveal["type"] for reveal in entry["reveals"]}
    statements = ast.parse(source).body

    runs = []
    seen = set()
    for flag in (True, False):
        signal.alarm(SECONDS_PER_RUN)
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                runs.append(
                    run(path, source, revealed, entry["errors"], flag, problems, seen)
                )
        finally:
            signal.alarm(0)

    counts["revealed"] += len(revealed)
    counts["revealed_seen"] += len(seen)
    for line in entry["errors"]:
        counts["errors"] += 1
        statement = next(
            (s for s in statements if s.lineno <= line <= (s.end_lineno or s.lineno)), None
        )
        if statement is None:
            continue
        # A definition does not run its body: an error inside one says what a call would do.
        if isinstance(statement, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            continue
        # Judged by the runs that got as far as the statement.
        reached = [raised for ran, raised in runs if statement.lineno in ran]
        if reached:
            counts["errors_seen"] += 1
        if reached and not any(statement.lineno in raised for raised in reached):
            problems.append(
                {
                    "path": path,
                    "line": line,
                    "kind": "false error",
                    "checker": "an error",
                    "python": "runs without raising",
                }
            )


def main():
    signal.signal(signal.SIGALRM, out_of_time)
    # Last, so that only what nothing else can find is stood in for.
    sys.meta_path.append(MissingModules())
    problems = []
    # How much of what the checker said Python got to see.
    counts = {"revealed": 0, "revealed_seen": 0, "errors": 0, "errors_seen": 0}
    for entry in json.load(sys.stdin):
        try:
            check(entry, problems, counts)
        except Exception as error:  # a fault in the harness itself, or a type it cannot read
            problems.append(
                {"path": entry["path"], "line": 0, "kind": f"harness: {error!r}"}
            )
    json.dump({"problems": problems, "counts": counts}, sys.stdout)


main()
