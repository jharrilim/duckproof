---
title: Names and imports
description: Undefined names, missing attributes, the standard library, import cycles and unbound locals.
---

## Undefined names

A name read where nothing binds it raises `NameError`; a name imported from a file of the project
that does not define it raises `ImportError`. Both are errors:

```python
from shapes import Cirle     # error: `shapes` does not define `Cirle`

def area(shape):
    return sahpe.radius      # error: `sahpe` is not defined
```

## Missing attributes

Reading an attribute that a module or class of the project does not have is an error too
(`shapes.Cirle`, `Circle.unti()`), unless something may give it the attribute: a base class or
metaclass outside the project, an assignment of an attribute by that name anywhere in the
project, or, for a module, `setattr` or a write through its `__dict__` with a name that is not
written out, or code that sets something on a module read out of `sys.modules` by a name not
known having run. A module's
`__getattr__` is followed with the name being read: the read is an error only if it raises on
every path.

A method reading from `self` an attribute that no class the object may be of ever sets is an
error: not the class, the classes it inherits from, nor any subclass in the project, in their
bodies or through `self` in their methods. A `__slots__` that lists it is not enough: reading a slot
nothing has filled raises. A mixin, a class with a method that raises `NotImplementedError`, and a
class with a base outside the project that is not a known class of the standard library are left
alone. Setting on `self` a name its `__slots__` leaves no room for is an error too.

## The standard library

For a module of the standard library, which names it has comes from typeshed's stubs and from a
record of what CPython 2.7 and 3.4 to 3.15 really have, both built into duckproof. A name none of
them has is an error: `json.laods`, `from json import dumsp`, `[].apend(1)`. One that some version
had (`time.clock`, until 3.8), or that a stub leaves out, is a warning. Its functions and classes are checked against the
signatures in their stubs, and a parameter handed on to one needs what the stub declares, as
far as iterating and calling go. Its variables are what their stubs declare (`os.sep` is a
`str`, `sqlite3.sqlite_version_info` a `tuple[int, int, int]`), or the value a constant is
given there (`logging.INFO` is `20`), taken on trust, so what is found from them is a warning:

```python
import json
from itertools import islice

def take(n, seq):            # (n: Unknown, seq: Iterable[Unknown])
    return tuple(islice(seq, n))

take(2, None)                # warning: `None` cannot be passed as `seq`: it is not iterable
json.loads()                 # warning: `json.loads` cannot be called this way: it is missing `s`
```

Calling one of its classes makes an object of it, and what a function or method returns is
what its stub declares. What such an object has is what the stub of its class lists, with the
classes it inherits from; so is what a string, number, list, dict, set or tuple has:

```python
import inspect, pathlib

path = pathlib.Path("setup.cfg")   # pathlib.Path
path.with_suffix(".toml")          # pathlib.Path
path.exits()                       # warning: `pathlib.Path` has no attribute `exits`
inspect.signature(take).parametres # warning: `inspect.Signature` has no attribute `parametres`
"a, b".splitt(",")                 # warning: `str` has no attribute `splitt`
```

A generic class's type variables are followed through the stubs: `signature.parameters` is a
`MappingProxyType[str, Parameter]`, whose `values()` is a `ValuesView[Parameter]`, and looping
over that, or indexing the mapping, gives an `inspect.Parameter`:

```python
for parameter in inspect.signature(take).parameters.values():
    parameter.kidn                 # warning: `inspect.Parameter` has no attribute `kidn`
```

Nothing is said of a name some object in the project is given, or tested for with `hasattr`,
nor of an object of a class whose objects may have more than its stub lists: an abstract class
or protocol (what is declared `Iterator` is some subclass of it), one with a metaclass or a base
the stubs do not describe, or one that answers any name with `__getattr__`. Nor of an object a
stub declares to be of a class its module has subclasses of (`ast.walk` gives `ast.AST`, which
is in fact some kind of node), until `isinstance` says which. Handing a function that needs a
name one a stub says may be of several classes is reported only when each of them lacks it.


These are warnings too: they rest on what a stub declares, which Python does not enforce. Code on a path only Python 2 takes (`if six.PY2:`, the
`else` of `if PY3:`) is left alone.

So is an import of a module the standard library no longer has, or does not have yet, in the
version of Python the code is to run on (see [Usage](../../usage/#target-python-version)), under typeshed's list of versions:

```python
import cgi                   # warning: the standard library of Python 3.15 has no module `cgi`: it was removed in 3.13

try:
    import telnetlib         # not reported: a failed import is caught
except ImportError:
    telnetlib = None

if sys.version_info >= (3, 12):
    from types import ModuleType as new_module
else:
    from imp import new_module   # not reported: under a test of the version
```

`distutils` is left alone too: setuptools provides it once the standard library does not.

## Import cycles

Modules that import each other can fail as they are imported. A module is visible to the
modules it imports while it runs, with only the names it has bound so far, so a name imported
from it, or read from it as an attribute, may not be there yet. The order the modules of the
project run in is replayed from what each certainly does at its top level:

```python
# always/models.py
from always.utils import slugify   # error: `slugify` cannot be imported from `always.utils`:
                                   # `always.utils` is still running, and binds `slugify` only further on

class Article(object): ...
DEFAULT_TITLE = "untitled"

# always/utils.py
from always.models import DEFAULT_TITLE   # error: likewise, when `always.utils` is imported first

def slugify(title): ...
```

It is an error when the cycle fails whichever of its modules is imported first, as here. When
it fails only from some of them, it is a warning, given only if a file nothing in the project
imports (a script, say) starts the cycle from one of those. An import inside a function, an
`if` or a `try` is not replayed, since it may not run then; nor is a module that may bind names
unseen (`exec`, `globals()`, `sys.modules[__name__]`) taken to lack a name, nor one that
defines `__getattr__`. `from package import submodule` always works, as Python imports the
submodule for it. An import under `if TYPE_CHECKING:` never runs, so it makes no cycle.

## Variables read before they are assigned

A binding anywhere it could come from counts, earlier or later in the file and on any path, so
a name used before it is bound is not reported as undefined. A function's own variable read
before anything assigns it is reported apart, since Python raises `UnboundLocalError` there:

```python
def normalize(dest):
    if isinstance(dest, Model):
        constructor = ModelConstructor
    elif isinstance(dest, Source):
        constructor = dict
    return constructor       # warning: `constructor` may be read before anything assigns it

normalize(3)                 # error: this call fails: `constructor` is read before anything assigns it
```

The warning is for a path that took another way through an `if`, or the first time through a
loop. Which paths count is in the reference for
[`name::maybe-unbound`](../../reference/diagnostics/#namemaybe-unbound).

## Scopes, Python 2 and annotations

The scopes are Python's: a function sees the functions around it but not a class around it. When
a name is left alone (a file that may bind names unseen, a `try` that catches `NameError`) is
listed under [`name::undefined`](../../reference/diagnostics/#nameundefined). A branch only
Python 2 takes (`if six.PY2:`, the `else` of `if py3k:`) is not followed at all: the checker
checks for Python 3. `except Error, e:` binds `e`, as Python 2 has it (see [Python 2](../python-2/)). An annotation
is checked where Python evaluates it: a parameter's or return's, unless the file has
`from __future__ import annotations` (on Python 3.14, which evaluates them only when asked
for, such an error does not raise).
