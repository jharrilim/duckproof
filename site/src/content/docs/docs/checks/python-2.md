---
title: Python 2
description: How Python 2 files are parsed and checked.
---

A file that does not parse as Python 3 is parsed again as Python 2, and kept as that when it
parses better. So is a file with `except Error, e:`, which Python 3.14 reads as catching the
tuple `(Error, e)` but legacy code means as `except Error as e:`: when the second name is
written as a variable is (`e`, `self.error`, `(a, b)`), not as a class is, so that
`except ValueError, TypeError:` stays Python 3.14's. Its Python 2 forms are read as the Python 3 code that does the same, and the file
is checked like any other:

```python
class Point(object):
    def __init__(self, x, y):
        self.x = x
        self.y = y

    def shifted(self, (dx, dy), scale=1):   # a parameter named `(dx, dy)`, unpacked in the body
        return Point(self.x + dx * scale, self.y + dy * scale)

    def show(self, out=sys.stdout):
        print >>out, "point:", `self`       # print("point:", repr(self), file=out)
        print self.nmae                     # error: `Point` and its subclasses never set `nmae`

def parse(text):
    try:
        x, y = text.split(",")
    except ValueError, e:                   # except ValueError as e:
        raise ValueError, "bad point"       # raise ValueError("bad point")
    return Point(int(x), int(y))

Point(1, 2).shifted(5)                      # error: `Literal[5]` cannot be passed as `(dx, dy)`: it is not iterable
```

So are `exec code in ns`, `<>`, `0777`, `10L`, `ur""`, `"C:\Users"` (no escape in Python 2's
`str`), `[x for x in 1, 2]`, `f(x for x in y,)`, `True, False = 1, 0`, `async` as a name, and
tabs mixed with spaces as Python 2 takes them. `raise E, V` makes `E(V)` when `V` is written
out, and otherwise is left to what `V` turns out to be (`None`, a tuple, an `E` already). A list
comprehension's variable is bound in the scope around it, and `__metaclass__` in a class body
is the class's metaclass. The parser is Ruff's, forked with a
Python 2 mode (`crates/ruff_python_parser`).

Python 2 code is a Python 2 file and the other modules of the package directory it is in, or
everything when checked with `--python-version 2.7`; not the packages around it or beside it,
since a Python 3 library may keep a Python 2 shim, or a legacy tool, in a corner. In it, an
import in a package that does not say it is relative imports the package's own module first,
as Python 2 has it: `import helpers` in `shapes/draw.py` is `shapes/helpers.py`, unless the file
has `from __future__ import absolute_import`. In a file that parses as Python 3 too, `import json`
beside a `json.py` is still the standard library's. A file that is not UTF-8 is read as its coding
declaration says when that is Latin-1, and with what is not UTF-8 replaced otherwise.

The standard library of Python 2 is not the one typeshed's stubs describe, so nothing that rests
on them is said of Python 2 code (`sys.maxint` is not reported), as of a branch only Python 2
takes. The rest of the checking is Python 3's: a branch only Python 3 takes is followed, and
`/` divides as Python 3 does.
