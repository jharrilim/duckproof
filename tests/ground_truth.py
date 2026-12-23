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
  are set;
- an error on a test of a `unittest.TestCase` class that passes. The checker runs a module's
  tests once the module has run, as unittest would, and reports a test that fails at its `def`,
  or at the class for one it inherits from elsewhere. So are they run here.

Names starting with `unknown_` stand for values the checker cannot know. Each fixture is run
twice, with all of them true and all of them false, so both ways through an `if unknown_flag:`
are seen.

Fixtures also use things they never define, to stand for code the checker cannot see: a module
that does not exist (`import framework`, `from unseen import register`). The checker claims
nothing about what such code does, so any behaviour will do for running the fixture; here they
are objects that accept whatever is done with them and do nothing. An `unknown_*` name imported
that way is the run's flag.
"""

import ast
import contextlib
import importlib.abc
import importlib.machinery
import io
import json
import re
import signal
import sys
import types
import unittest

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
    if items is not None and items.endswith(", ..."):
        # A tuple of a length not known, each item of one type.
        return isinstance(value, tuple) and all_admit(items[: -len(", ...")], value)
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
    # A class of the standard library itself, as a value (`stub[builtins.object]`), by its name.
    stub = inside(shown, "stub")
    if stub is not None:
        return isinstance(value, type) and value.__name__ == stub.rsplit(".", 1)[1]
    if inside(shown, "module") is not None:
        return isinstance(value, types.ModuleType)
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", shown):
        return any(cls.__name__ == shown for cls in type(value).__mro__)
    # A class of the standard library, by the module its stub is in: where the class is
    # defined at run time may differ (`pathlib.Path` is `pathlib._local.Path` in 3.13).
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]*", shown):
        name = shown.rsplit(".", 1)[1]
        return any(cls.__name__ == name for cls in type(value).__mro__)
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


# The value `unknown_*` names have in the run under way, however they are reached.
FLAG = [True]


def stand_in(name):
    """A class for a name written like one (it may be inherited from), else an object. An
    `unknown_*` name, imported from a module that is not there, is the run's flag."""
    if name.startswith("unknown_"):
        return FLAG[0]
    return type(name, (Opaque,), {}) if name[:1].isupper() else Opaque()


class MissingModules(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    """Makes a module that cannot be found importable, with a stand-in for every attribute."""

    def find_spec(self, name, path, target=None):
        # What the standard library does not have is not code unseen: importing it fails.
        if name.partition(".")[0] in sys.stdlib_module_names:
            return None
        return importlib.machinery.ModuleSpec(name, self, is_package=True)

    def create_module(self, spec):
        module = types.ModuleType(spec.name)
        module.__getattr__ = stand_in
        return module

    def exec_module(self, module):
        pass


# --- Running a fixture ------------------------------------------------------------------------


class TookTooLong(Exception):
    pass


def out_of_time(signum, frame):
    raise TookTooLong()


def run(path, source, revealed, flagged, flag, problems, seen, root=None):
    """Runs the fixture once. Returns the first lines of the statements that ran, and of those
    that raised.

    A fixture that is the running file of a directory of modules (`root`) imports them from
    there, afresh on each run.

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
    # The fixture runs as the module `__main__`, as a script does: `sys.modules[__name__]` is
    # the module whose names it binds. A name nothing binds is not stood in for: reading it
    # raises, as the checker says.
    module = types.ModuleType("__main__")
    scope = module.__dict__
    scope["reveal_type"] = reveal_type
    for name in set(re.findall(r"\bunknown_\w+", source)):
        scope[name] = flag
    main = sys.modules["__main__"]
    sys.modules["__main__"] = module
    loaded = set(sys.modules)
    if root is not None:
        sys.path.insert(0, root)
    try:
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
        try:
            tests = run_tests(tree, scope)
        except TookTooLong:
            tests = {}
    finally:
        sys.modules["__main__"] = main
        if root is not None:
            sys.path.remove(root)
            for name in set(sys.modules) - loaded:
                del sys.modules[name]
    return ran, raised, tests


def run_tests(tree, scope):
    """Runs the tests of each `unittest.TestCase` class the fixture defines, as unittest would
    once the fixture is imported. Returns, for the line the checker reports each test at,
    whether one run there raised: the method's `def` in the first class of the fixture that
    defines it, or the class's own line for a test it inherits from elsewhere.
    """
    classes = {node.name: node for node in tree.body if isinstance(node, ast.ClassDef)}
    results = {}
    loader = unittest.TestLoader()
    for value in list(scope.values()):
        if not (isinstance(value, type) and issubclass(value, unittest.TestCase)):
            continue
        if value.__module__ != "__main__" or value.__name__ not in classes:
            continue
        for name in loader.getTestCaseNames(value):
            line = classes[value.__name__].lineno
            for owner in value.__mro__:
                node = classes.get(owner.__name__)
                if node is None or owner.__module__ != "__main__":
                    continue
                defs = [
                    f
                    for f in node.body
                    if isinstance(f, (ast.FunctionDef, ast.AsyncFunctionDef)) and f.name == name
                ]
                if defs:
                    line = defs[-1].lineno
                    break
            result = unittest.TestResult()
            value(name).run(result)
            if any("TookTooLong" in trace for _, trace in result.errors):
                raise TookTooLong()
            if result.skipped:
                continue
            failed = bool(result.errors or result.failures or result.expectedFailures)
            results[line] = results.get(line, False) or failed
    return results


def check(entry, problems, counts):
    path = entry["path"]
    with open(path, encoding="utf-8") as file:
        source = file.read()
    revealed = {reveal["line"]: reveal["type"] for reveal in entry["reveals"]}
    statements = ast.parse(source).body

    runs = []
    seen = set()
    for flag in (True, False):
        FLAG[0] = flag
        signal.alarm(SECONDS_PER_RUN)
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                runs.append(
                    run(path, source, revealed, entry["errors"], flag, problems, seen,
                        entry.get("root"))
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
        # Unless it is at a test unittest runs, which says the test fails.
        if isinstance(statement, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            tested = [tests[line] for _, _, tests in runs if line in tests]
            if tested:
                counts["errors_seen"] += 1
            if tested and not any(tested):
                problems.append(
                    {
                        "path": path,
                        "line": line,
                        "kind": "false error",
                        "checker": "an error",
                        "python": "the test passes",
                    }
                )
            continue
        # Judged by the runs that got as far as the statement.
        reached = [raised for ran, raised, _ in runs if statement.lineno in ran]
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
    # The modules of a fixture directory are imported from the source tree: leave no
    # bytecode there.
    sys.dont_write_bytecode = True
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
