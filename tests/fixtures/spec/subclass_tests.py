# `issubclass(class, classinfo)`: whether a class is, or inherits from, another or one of a
# tuple (which may hold tuples). A class is a subclass of itself, and of `object`. `type(object)`
# gives the class of any value (3.1), so `issubclass(type(value), class)` asks what
# `isinstance(value, class)` does of a value that has not set its own `__class__`; django's
# `force_text` asks it that way. `bool` inherits from `int`, and no other of the builtin types
# a value is written in inherits from another of them.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import abc
import collections
import os
import sys

unsure = os.environ.get("NOT_SET_ANYWHERE")

if sys.version_info[0] == 3:
    text_type = str
    string_types = (str,)
else:
    text_type = unicode
    string_types = (basestring,)


class Plain(object):
    pass


class Text(str):
    pass


class Table(dict):
    pass


class Broken(ValueError):
    pass


# --- The type of a value of a builtin type.
reveal_type(issubclass(type("x"), str))  # expect: Literal[True]
reveal_type(issubclass(type("x"), text_type))  # expect: Literal[True]
reveal_type(issubclass(type("x"), string_types))  # expect: Literal[True]
reveal_type(issubclass(type("x"), int))  # expect: Literal[False]
reveal_type(issubclass(type("x"), (int, str)))  # expect: Literal[True]
reveal_type(issubclass(type("x"), (int, (list, str))))  # expect: Literal[True]
reveal_type(issubclass(type(1), int))  # expect: Literal[True]
reveal_type(issubclass(type(1), bool))  # expect: Literal[False]
reveal_type(issubclass(type(1), float))  # expect: Literal[False]
reveal_type(issubclass(type(True), int))  # expect: Literal[True]
reveal_type(issubclass(type(1.5), float))  # expect: Literal[True]
reveal_type(issubclass(type([]), list))  # expect: Literal[True]
reveal_type(issubclass(type([]), tuple))  # expect: Literal[False]
reveal_type(issubclass(type(()), tuple))  # expect: Literal[True]
reveal_type(issubclass(type({}), dict))  # expect: Literal[True]
reveal_type(issubclass(type({}), collections.OrderedDict))  # expect: Literal[False]
reveal_type(issubclass(type({1}), set))  # expect: Literal[True]
reveal_type(issubclass(type(None), int))  # expect: Literal[False]
reveal_type(issubclass(type("x"), object))  # expect: Literal[True]
reveal_type(issubclass(type("x"), Plain))  # expect: Literal[False]
reveal_type(issubclass(type("x"), Text))  # expect: Literal[False]
reveal_type(issubclass("x".__class__, str))  # expect: Literal[True]


# --- The builtin types, by name or held under another.
reveal_type(issubclass(str, str))  # expect: Literal[True]
reveal_type(issubclass(bool, int))  # expect: Literal[True]
reveal_type(issubclass(int, bool))  # expect: Literal[False]
reveal_type(issubclass(str, (bytes, int)))  # expect: Literal[False]
reveal_type(issubclass(collections.OrderedDict, dict))  # expect: Literal[True]
reveal_type(issubclass(dict, collections.OrderedDict))  # expect: Literal[False]
reveal_type(issubclass(ValueError, (KeyError, Exception)))  # expect: Literal[True]
reveal_type(issubclass(KeyError, ValueError))  # expect: Literal[False]
reveal_type(issubclass(type, object))  # expect: Literal[True]


# --- Classes of the program, and the types of their objects.
reveal_type(issubclass(Plain, object))  # expect: Literal[True]
reveal_type(issubclass(type(Plain()), Plain))  # expect: Literal[True]
reveal_type(issubclass(type(Plain()), str))  # expect: Literal[False]
reveal_type(issubclass(Text, str))  # expect: Literal[True]
reveal_type(issubclass(type(Text("x")), str))  # expect: Literal[True]
reveal_type(issubclass(Table, dict))  # expect: Literal[True]
reveal_type(issubclass(Table, list))  # expect: Literal[False]
reveal_type(issubclass(Broken, Exception))  # expect: Literal[True]
reveal_type(issubclass(Broken, KeyError))  # expect: Literal[False]
reveal_type(issubclass(type(Plain), type))  # expect: Literal[True]


# --- One of several: known where the answer is the same for each.
either = "x" if unsure else "y"
reveal_type(issubclass(type(either), str))  # expect: Literal[True]
either = "x" if unsure else 1
reveal_type(issubclass(type(either), str))  # expect: bool
reveal_type(issubclass(type(either), (str, int)))  # expect: Literal[True]


# --- The path it decides.
def force_text(value):
    if issubclass(type(value), text_type):
        return value
    return str(value)


reveal_type(force_text("+"))  # expect: Literal["+"]
reveal_type(force_text(3))  # expect: Literal["3"]
reveal_type(force_text("%(name)s+") % {"name": "a"})  # expect: Literal["a+"]


# --- `isinstance` asks the same of a value's class.
reveal_type(isinstance(Broken(), ValueError))  # expect: Literal[True]
reveal_type(isinstance(Broken(), (KeyError, OSError)))  # expect: Literal[False]
reveal_type(isinstance(Text("x"), str))  # expect: Literal[True]
reveal_type(isinstance(Text("x"), int))  # expect: Literal[False]
reveal_type(isinstance(None, type(None)))  # expect: Literal[True]
reveal_type(isinstance(1, type(None)))  # expect: Literal[False]


# --- A class that says which classes are its subclasses (`ABC.register`, 3.3.4).
class Registers(abc.ABC):
    pass


Registers.register(str)
reveal_type(issubclass(str, Registers))  # expect: Literal[True]
reveal_type(issubclass(type("x"), Registers))  # expect: Literal[True]
reveal_type(issubclass(int, Registers))  # expect: Literal[False]
