# A module of the standard library, or an object of a builtin type, has the names it has (3.2,
# 3.3.2; 7.11 for `from`): reading another raises AttributeError, and importing one ImportError. A
# name that some version of Python had (`time.clock`, until 3.8) is one a program may still ask for.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import inspect
import itertools
import json
import threading
import time


def outcome(call):
    try:
        call()
    except AttributeError:
        return "raised"
    except ImportError:
        return "no such name"
    return "read"


def of_a_module():
    return json.dumsp


def of_a_class():
    return itertools.chain.from_iterables


def of_a_list():
    found = []
    found.apend(1)


def of_a_string():
    return "a".uper()


def imported():
    from json import dumsp

    return dumsp


# There, though typeshed's stubs leave it out.
def left_out():
    return json.codecs


def removed():
    return time.clock


reveal_type(outcome(of_a_module))  # expect: Literal["raised"]
reveal_type(outcome(of_a_class))  # expect: Literal["raised"]
reveal_type(outcome(of_a_list))  # expect: Literal["raised"]
reveal_type(outcome(of_a_string))  # expect: Literal["raised"]
reveal_type(outcome(imported))  # expect: Literal["no such name"]
reveal_type(outcome(left_out))  # expect: Literal["read"]
reveal_type(outcome(removed))  # expect: Literal["raised"]


# Handed around, an object has no more names than its type.
def count(items):
    return items.lenght()


def handed():
    return count([1])


reveal_type(outcome(handed))  # expect: Literal["raised"]


# The program gives a module, and an object that takes them, names of its own.
json.added = 1
reveal_type(json.added)  # expect: Literal[1]

for name in json.loads('["computed"]'):
    setattr(threading, name, 2)
reveal_type(threading.computed)  # expect: Literal[2]

worker = threading.Thread(target=of_a_module)
for name in json.loads('["note"]'):
    setattr(worker, name, 3)
reveal_type(worker.note)  # expect: Literal[3]


# Asked for before it is read, and read only where it is there.
def optional():
    if hasattr(inspect, "getargspecs"):
        return inspect.getargspecs
    try:
        return inspect.getfullargspecs
    except AttributeError:
        return "neither"


reveal_type(optional())  # expect: Literal["neither"]
