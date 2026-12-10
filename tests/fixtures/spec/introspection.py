# Listing what an object has, as the Python Library Reference defines it: `dir(obj)` is the
# sorted list of the names of its attributes (for a class, its own and its bases', recursively,
# `object`'s among them; for an object, those and the ones it holds itself); and
# `inspect.getmembers(obj, predicate)` is `(name, getattr(obj, name))` for each of those names,
# sorted by name, keeping the pairs whose value the predicate says yes to. A call binds keyword
# arguments to parameters by name (language reference 6.3.4).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import inspect

from unseen import unknown_flag

registry = {"ready": False}


class Base(object):
    def inherited(self):
        return "base"


class Thing(Base):
    size = 3

    def method(self):
        return "method"

    @classmethod
    def build(cls):
        return cls()

    @staticmethod
    def helper():
        return "helper"

    @property
    def shown(self):
        return "shown"

    def _hidden(self):
        return "hidden"


# --- `dir`: sorted, inherited names included, `object`'s among them.
names = dir(Thing)
reveal_type("method" in names)  # expect: Literal[True]
reveal_type("inherited" in names)  # expect: Literal[True]
reveal_type("__init__" in names)  # expect: Literal[True]
reveal_type("missing" in names)  # expect: Literal[False]
shown = [name for name in names if not name.startswith("__")]
reveal_type(shown == ["_hidden", "build", "helper", "inherited", "method", "shown", "size"])  # expect: Literal[True]

thing = Thing()
thing.own = 1
reveal_type("own" in dir(thing))  # expect: Literal[True]
reveal_type("own" in dir(Thing))  # expect: Literal[False]


# --- `getmembers` with `isfunction`: plain methods and static methods, by name.
functions = inspect.getmembers(Thing, inspect.isfunction)
reveal_type([name for name, value in functions] == ["_hidden", "helper", "inherited", "method"])  # expect: Literal[True]
reveal_type(len(functions))  # expect: Literal[4]
reveal_type(functions[0][0])  # expect: Literal["_hidden"]
reveal_type(functions[1][0])  # expect: Literal["helper"]
reveal_type(functions[2][0])  # expect: Literal["inherited"]
reveal_type(functions[3][0])  # expect: Literal["method"]
reveal_type(functions[3][1](thing))  # expect: Literal["method"]

# By keyword, the same.
by_keyword = inspect.getmembers(Thing, predicate=inspect.isfunction)
reveal_type(len(by_keyword))  # expect: Literal[4]

# `ismethod`: through the class, class methods.
methods = inspect.getmembers(Thing, inspect.ismethod)
reveal_type(len(methods))  # expect: Literal[1]
reveal_type(methods[0][0])  # expect: Literal["build"]


# --- A predicate of the project's, called once with each value.
seen = []


def counted(value):
    seen.append(value)
    return False


reveal_type(inspect.getmembers(Thing, counted))  # expect: list[Never]
reveal_type(len(seen) == len(dir(Thing)))  # expect: Literal[True]


# --- A predicate that may be either of two.
predicate = inspect.isfunction if unknown_flag else inspect.ismethod
either = inspect.getmembers(Thing, predicate=predicate)
reveal_type(len(either) > 0)  # expect: Literal[True]


# --- As django copies a queryset's methods onto a manager class.
class QuerySet(object):
    def count(self):
        registry["ready"] = True
        return 0

    def _private(self):
        return 1


def create_method(name, method):
    def manager_method(self, *args, **kwargs):
        return getattr(self.get_queryset(), name)(*args, **kwargs)

    manager_method.__name__ = method.__name__
    return manager_method


class BaseManager(object):
    def get_queryset(self):
        return QuerySet()

    @classmethod
    def from_queryset(cls, queryset_class):
        new_methods = {}
        for name, method in inspect.getmembers(queryset_class, predicate=inspect.isfunction):
            if hasattr(cls, name):
                continue
            queryset_only = getattr(method, "queryset_only", None)
            if queryset_only or (queryset_only is None and name.startswith("_")):
                continue
            new_methods[name] = create_method(name, method)
        class_dict = {"_queryset_class": queryset_class}
        class_dict.update(new_methods)
        return type("ManagerFromQuerySet", (cls,), class_dict)


Manager = BaseManager.from_queryset(QuerySet)
reveal_type(registry["ready"])  # expect: Literal[False]
reveal_type(Manager.__name__)  # expect: Literal["ManagerFromQuerySet"]
reveal_type(hasattr(Manager, "_private"))  # expect: Literal[False]
reveal_type(Manager().count())  # expect: Literal[0]
reveal_type(registry["ready"])  # expect: Literal[True]
