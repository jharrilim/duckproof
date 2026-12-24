# A parameter's annotation is not enforced (8.7), so what a stub declares proves nothing; but many
# functions of the standard library need a number, a string or a path, and raise `TypeError` for `None`
# (exceptions.html), whatever else they are given.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
import re
import time


def number(text):
    try:
        return int(text)
    except TypeError:
        return "refused"


none = number(None)
reveal_type(none)  # expect: Literal["refused"]

seven = number(7)
reveal_type(seven)  # expect: Literal[7]

try:
    re.match("a", None)
    matched = "ran"
except TypeError:
    matched = "refused"
reveal_type(matched)  # expect: Literal["refused"]

try:
    os.path.join("a", None)
    joined = "ran"
except TypeError:
    joined = "refused"
reveal_type(joined)  # expect: Literal["refused"]

try:
    "a".startswith(None)
    started = "ran"
except TypeError:
    started = "refused"
reveal_type(started)  # expect: Literal["refused"]

try:
    time.localtime(None)
    told = "ran"
except TypeError:
    told = "refused"
reveal_type(told)  # expect: Literal["ran"]

try:
    try:
        int(None)
    except AttributeError:
        pass
    passed = "ran"
except TypeError:
    passed = "refused"
reveal_type(passed)  # expect: Literal["refused"]
