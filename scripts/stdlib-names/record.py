"""Records what the modules and classes of the standard library really have under this interpreter.

Run by `update.py` once under each version of CPython, 2.7 included, so it keeps to what all of them
can run. Reads the modules and classes typeshed lists (JSON) from the file named first, and writes to
the one named second, for each that exists here, the names it has.
"""
import ast
import json
import pkgutil
import sys

# Importing these does something, or is of no use.
SKIPPED = {"antigravity", "this", "__main__"}


def public(name):
    return not name.startswith("_")


def by_code(cls, name):
    """Whether class `cls` itself has a method `name` written in Python."""
    return isinstance(vars(cls).get(name), type(public))


def source_tree(module, trees={}):
    """The module's syntax tree, or None for one not written in Python."""
    name = getattr(module, "__name__", None)
    if name not in trees:
        path = getattr(module, "__file__", None) or ""
        if path.endswith(".pyc"):
            path = path[:-1]
        trees[name] = None
        if path.endswith(".py"):
            with open(path, "rb") as file:
                trees[name] = ast.parse(file.read())
    return trees[name]


def set_attributes(tree, done={}):
    """Every name set as an attribute of anything in `tree`."""
    if id(tree) not in done:
        names = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Store):
                names.add(node.attr)
            elif isinstance(node, ast.Call) and getattr(node.func, "id", None) == "setattr":
                name = node.args[1] if len(node.args) > 1 else None
                name = getattr(name, "value", getattr(name, "s", None))
                if isinstance(name, str):
                    names.add(name)
        done[id(tree)] = names
    return done[id(tree)]


def sets_unseen(tree, done={}):
    """The classes in `tree` that set attributes on their objects under names not written."""
    if id(tree) not in done:
        done[id(tree)] = {
            node.name
            for node in ast.walk(tree)
            if isinstance(node, ast.ClassDef) and any(sets_one_unseen(n) for n in ast.walk(node))
        }
    return done[id(tree)]


def sets_one_unseen(node):
    if isinstance(node, ast.Call):
        called = getattr(node.func, "id", getattr(node.func, "attr", None))
        if called in ("setattr", "__setattr__") and len(node.args) > 1:
            if getattr(node.args[0], "id", None) != "self" and len(node.args) > 2:
                return False
            given = node.args[-2]
            return not isinstance(getattr(given, "value", getattr(given, "s", None)), str)
        # `self.__dict__.update(...)`
        on = getattr(node.func, "value", None)
        return called == "update" and getattr(on, "attr", None) == "__dict__"
    if isinstance(node, ast.Assign):
        for target in node.targets:
            target = target.value if isinstance(target, ast.Subscript) else target
            if getattr(target, "attr", None) == "__dict__":
                return True
    return False


def of_module(module):
    names = set(dir(module))
    names.update(name for _, name, _ in pkgutil.iter_modules(getattr(module, "__path__", [])))
    tree = source_tree(module)
    if tree is not None:
        for node in ast.walk(tree):
            # Bound when some function is called.
            if isinstance(node, ast.Global):
                names.update(node.names)
        for node in tree.body:
            if isinstance(node, ast.FunctionDef) and node.name == "__getattr__":
                # It answers to the names its body has, or to those of a table it looks in.
                for inner in ast.walk(node):
                    text = getattr(inner, "value", None)
                    if isinstance(text, str):
                        names.add(text)
                    if isinstance(inner, ast.Name):
                        table = getattr(module, inner.id, None)
                        if isinstance(table, (dict, set, frozenset, list, tuple)):
                            names.update(key for key in table if isinstance(key, str))
    # A module written in C has one for the names it warns about, `__version__` and the like.
    return names


def of_class(cls):
    names = set(dir(cls))
    open_ = False
    # What the class itself answers to by its metaclass, `type` aside.
    names.update(set(dir(type(cls))) - set(dir(type)))
    members = getattr(cls, "__members__", ())
    names.update(members if hasattr(members, "keys") else ())
    for base in getattr(cls, "__mro__", (cls,)):
        tree = None
        module = sys.modules.get(getattr(base, "__module__", None))
        if module is not None and base is not object:
            tree = source_tree(module)
        if tree is not None:
            names.update(set_attributes(tree))
            if by_code(base, "__getattribute__") or base.__name__ in sets_unseen(tree):
                open_ = True
        if "__getattr__" in vars(base):
            open_ = True
    for meta in type(cls).__mro__ if isinstance(cls, type) else ():
        if meta not in (type, object) and "__getattr__" in vars(meta) and "__members__" not in dir(cls):
            open_ = True
    return names, open_


def main():
    with open(sys.argv[1]) as file:
        listed = json.load(file)
    imported = {}
    for name in sorted(listed):
        if name.split(".")[0] in SKIPPED or name in SKIPPED:
            continue
        try:
            __import__(name)
            imported[name] = sys.modules[name]
        except BaseException:
            pass
    modules, classes = {}, {}
    for name, module in imported.items():
        modules[name] = [sorted(n for n in of_module(module) if public(n)), False]
        for dotted in listed[name]:
            value = module
            for part in dotted.split("."):
                value = getattr(value, part, None)
            if value is None:
                continue
            if not isinstance(value, type) and type(value).__name__ != "classobj":
                # A function here, or a special form of `typing`: what calling it gives is not known.
                classes[name + "." + dotted] = [[], True]
                continue
            names, open_ = of_class(value)
            classes[name + "." + dotted] = [sorted(n for n in names if public(n)), open_]
    with open(sys.argv[2], "w") as file:
        json.dump({"modules": modules, "classes": classes}, file)


main()
