# `isinstance` with a builtin class narrows what a value may be, as it does with a class of the
# project: a function is never a `str`, a string never a `list`. So does a builtin class held
# under another name, as bottle's `basestring = str` on Python 3: a builtin class read as a
# value is that class, not `Unknown`. Before, neither narrowed, and bottle's `route` was
# taken to hand a function to `load`, which looks through a string with `in`.
import os

basestring = str


def target():
    return 1


def pick():
    return "/path" if os.environ.get("PICK") else target


picked = pick()
reveal_type(picked)
if isinstance(picked, str):
    reveal_type(picked)
else:
    reveal_type(picked)
if isinstance(picked, basestring):
    reveal_type(picked)
if isinstance(picked, (list, tuple)):
    reveal_type(picked)
reveal_type(isinstance(target, basestring))
reveal_type(basestring)


# A value a stub declares `str` that `isinstance` finds is `bytes` is not what the stub says
# there: nothing is said of it, rather than that a `str` has no `decode`.
from pprint import pformat


def shown(value):
    text = pformat(value)
    if isinstance(text, bytes):
        reveal_type(text)
        text = text.decode("utf-8")
    return text


reveal_type(shown(1))
