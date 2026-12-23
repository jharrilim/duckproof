# Names a module of the standard library does not have: an error, as no version of CPython has
# them (crates/tycheck/recorded/stdlib.txt).
import collections
import json
import os.path
import sys

print(json.loads("1"), os.path.join("a", "b"), collections.OrderedDict())
json.laods("1")                       # error: misspelled
os.path.joinn                         # error: misspelled
from json import dumsp                # error: misspelled
print(json.decoder, os.sep, sys.platform)   # submodules and platform values are there

# What a module has only on Python 2, on a path only Python 2 takes.
PY2 = sys.version_info[0] == 2
if PY2:
    text = unicode
    big = sys.maxint
else:
    big = sys.maxsize
if sys.version_info >= (3,):
    pass
else:
    from itertools import imap
small = PY2 and sys.maxint

# Asked about first, or in a `try` that catches the failure.
if hasattr(os, "getcwdu"):
    cwd = os.getcwdu()
try:
    json.loadz("1")
except AttributeError:
    pass

# A branch only Python 2 takes is not followed: what it would do does not happen.
import time

PY3K = sys.version_info >= (3, 0)
if PY3K:
    clock = time
else:
    eval("pass")                      # would make every name of the module unknown
    clock = None
reveal_type(clock)                    # module[time]
reveal_type(json)                     # module[json]
