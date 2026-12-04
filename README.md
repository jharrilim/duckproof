# duckproof

A Python type checker built on the ideas explored in
[duckstruct](https://github.com/jharrilim/duckstruct):

- **Duck constraints.** An unannotated parameter is not `Any`. The checker infers what the
  function body needs from it and checks every call against that requirement.
- **Values are types.** The type of `1` is `Literal[1]`, not `int`. Inference doubles as partial
  evaluation: operators fold, and a call re-evaluates the callee with its argument types, so
  results stay as precise as the inputs.
- **Constraints follow control flow.** Only what every completing path reads is required. An
  attribute read on some paths is optional (`Protocol[x, y?]`), a path that handles `None` makes
  `None` acceptable (`None | Protocol[x]`), and `hasattr` / `isinstance` checks guard the reads
  behind them.
- **Unknown is not an error.** Anything the checker does not model yet is `Unknown` and is
  compatible with everything, so it only reports what it can prove.

```python
class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y

class Flat:
    def __init__(self, x):
        self.x = x

def slope(coords):
    return coords.x / coords.y

reveal_type(slope)                # (coords: Protocol[x, y]) -> Unknown
reveal_type(slope(Point(10, 2)))  # Literal[5.0]
slope(Flat(10))                   # error: `Flat` cannot be passed as `coords`: missing attribute `y`
```

## Usage

```bash
cargo run -- check path/to/file_or_dir
```

The files given are checked together as one project, so imports between them are followed: a
function imported from another file is called with the caller's arguments, in its own module's
scope, and an error about it points back into its file. A file's module name comes from its path,
starting at the nearest ancestor directory that has no `__init__.py`. Anything imported from
outside the files given (the standard library, installed packages) is `Unknown`.

Diagnostics go to stdout and a one-line summary to stderr. The exit code is 0 when there are no
errors, 1 when there are, and 2 when a file could not be read.

`--python-version 3.11` says which version of Python the code is to run on. An import of a
module of the standard library that version does not have gets a warning (`import cgi` on 3.13,
`import tomllib` on 3.10). The default is the newest version typeshed's stubs know of, and on
Python 2, which they do not cover, nothing is said. `--python-version 2.7` also makes all the
code Python 2, whose imports may be implicitly relative (see Python 2).

`--output-format` selects how diagnostics are printed:

| Format    | Output                                                                       |
| --------- | ---------------------------------------------------------------------------- |
| `full`    | Source snippets with underlined spans. The default on a terminal.            |
| `concise` | One line per diagnostic. The default when stdout is piped or captured.       |
| `json`    | One JSON document: `{"diagnostics": [...], "summary": {"files", "errors"}}`. |

A concise line carries everything about the diagnostic, including the related location that
explains it, so agents and scripts need no second lookup:

```text
slope.py:18:7: error[type::duck-constraint]: `Flat` cannot be passed as `coords`: missing attribute `y`; slope.py:12:11: `slope` requires `coords` to be `Protocol[x, y]`
```

In JSON, each diagnostic has `file`, `code`, `severity` (`error`, `warning` or `info`), `message`,
`range`, `related` (other locations, each with `file`, `message` and `range`) and `notes`. Lines
and columns are 1-based, columns count characters, and a range's `end` is exclusive.

### Signatures

`duckproof signatures` prints what was inferred for every function instead of what is wrong: one
line per function or method, in source order.

```bash
cargo run -- signatures path/to/file_or_dir
```

```text
flow.py:17:5: def describe(shape: Protocol[y?, x?], verbose)
flow.py:30:5: def x_or_zero(point: None | Protocol[x])
flow.py:75:5: def pick(flag) -> Point | None
```

This answers "what does this function expect?" for unannotated code without reading its body.
An attribute marked `?` is read on only some paths. A parameter with no known requirement is
printed bare, and an unknown return type is left out. Names are qualified like `__qualname__`
(`Point.__init__`, `outer.<locals>.inner`), and a default is shown as `=...`. `*args` and
`**kwargs` stand for the variadic parameters whatever they are called.

`--output-format json` prints `{"signatures": [...], "summary": {"files", "functions"}}`. Each
signature has `file`, `line`, `column`, `name`, `signature` (the text form), `params` (each with
`name`, `constraint`, `has_default` and `keyword_only`), `has_varargs`, `has_kwargs` and `returns`;
`constraint` and `returns` are `null` when unknown.

## Layout

The root package builds the `duckproof` binary; the pipeline lives in `crates/`, front to back:

| Crate         | Role                                                                          |
| ------------- | ----------------------------------------------------------------------------- |
| `diagnostics` | Diagnostic model shared by every phase, plus the full, concise and JSON emitters. |
| `hir`         | Parses with Ruff's parser and lowers to an arena-backed HIR.                  |
| `tycheck`     | `Ty`, scopes, and inference (`infer/` is split by concern: calls, operators). |
| `cli`         | The `duckproof` command line.                                                 |

`crates/tycheck/typeshed/` is the standard library part of
[typeshed](https://github.com/python/typeshed), pinned at a commit and built into the binary by
`crates/tycheck/build.rs`; its `README.md` says which commit and how to update it.

Unsupported syntax lowers to `Unsupported` HIR nodes, which infer as `Unknown`. Supporting a new
construct means adding a HIR node, its lowering in `crates/hir/src/lower.rs`, and its rule in
`crates/tycheck/src/infer.rs`.

## Testing

```bash
cargo test --workspace
```

End-to-end tests live in `tests/tycheck.rs`. Each fixture in `tests/fixtures/` is checked and its
rendered diagnostics are compared to an [insta](https://insta.rs) snapshot in `tests/snapshots/`;
use `reveal_type(...)` in a fixture to pin an inferred type. Review snapshot changes with
`cargo insta review`, or accept them all with `INSTA_UPDATE=always cargo test`.

`tests/ground_truth.rs` checks the checker against Python itself. It runs every single-file
fixture in real Python and requires each type the checker reveals to admit the value Python has
there, and each error it reports to be on a statement that does raise. The snapshots record what
the checker says; this asks whether it is true. Python comes from [`uv`](https://docs.astral.sh/uv/)
(`uv run --no-project python`); without `uv` the test is skipped with a note.

## Control flow

Each branch of an `if`, conditional expression, `and` / `or`, or loop is inferred on its own copy
of the path state (`Scope`), and the copies are joined where the paths meet, so a variable bound
differently on two paths gets a union type. A condition whose value is known selects its branch
instead, which is what makes calls precise: `x_or_zero(None)` below is `Literal[0]`.

```python
def x_or_zero(point):       # (point: None | Protocol[x]) -> Unknown
    if point is None:
        return 0
    return point.x

def describe(shape, verbose):  # (shape: Protocol[y?, x?], verbose: Unknown) -> Unknown
    if verbose:
        return shape.y
    return shape.x
```

Loops are inferred as running any number of times, never executed: silent passes join in what
one more iteration produces until the state stops changing, and the reported pass starts from that
state. A loop that has not settled after 8 passes forgets everything it could have changed. A
function defined in a loop, or by a call made in one, is the same function on every pass, closing
over the same variables, so such a loop settles too.

## Calls and methods

Arguments are matched to parameters as Python does it: by position, by keyword, with defaults,
keyword-only parameters, `*args` and `**kwargs`. A call that does not fit is reported, and one
that does is checked against the duck constraints and then evaluated. A default is evaluated only
when it is a literal. An error on a call says that the call fails if it is made, not that the line
makes it: `flag and read(None)` is reported whatever `flag` is. Only `type::failing-call` also
claims the call is reached. A call that fails on some paths through what it calls, but not on
every one, gets a `type::may-fail` warning:

```python
def describe(item, verbose):
    if verbose:
        return item.name
    return "item"

describe(None, True)         # error: this call fails: `None` has no attribute `name`
describe(None, flag)         # warning: this call may fail
```

A call in a function to a function the module defines further down, or to the function itself,
cannot be checked where the body is inferred, since the name is not bound yet. It is checked once
the module has run, against what the name holds then, unless something rebinds the name or a
`try` around the call catches what it would raise. An argument whose value is known where the call
is (`None`, a number, a string) is checked against what the function requires of it:

```python
def total(items):
    return add_all(items, 0, 1)  # error: `add_all` takes 2 positional argument(s) but 3 were given

def nothing():
    return add_all(None, 0)  # error: `None` cannot be passed as `items`: it is not iterable

def add_all(items, start):
    return sum(items, start)
```

A method looked up on an instance is bound to it. What the method does to `self` is carried back
to the variable it was called on:

```python
counter = Counter(start=5)
counter.increment(by=10)
reveal_type(counter.count)   # Literal[15]
```

A class inherits what its bases have, found in Python's method resolution order, and `super()`
continues along it. A base that is not a class of the project (a framework class, say) may provide
anything, so such a class is never reported as missing an attribute. Whatever made the class
(a metaclass, as for an `enum.Enum`) may also have changed the values written in its body, so
those are `Unknown`; its methods are still its methods.

A decorator is called like any other value (a function, a bound method such as `registry.add`, a
class, an instance with `__call__`), and what it returns is what the decorated name holds. One
the checker does not know (a library's) may replace the function or class with anything, so the
name is `Unknown`.

`staticmethod`, `classmethod` and `property` are known:

```python
class Circle:
    def __init__(self, radius):
        self.radius = radius

    @classmethod
    def unit(cls):
        return cls(1)

    @property
    def diameter(self):
        return self.radius * 2

Circle.unit().radius         # Literal[1]: bound to the class it is read through
Circle.unit(3)               # error: `unit` takes 0 positional argument(s) but 1 were given
Circle(4).diameter           # Literal[8]: reading a property runs its getter
Circle(4).diameter()         # error: `Literal[8]` is not callable
```

A property with a setter stays a property; assigning it runs the setter, which is not followed, so
the object is forgotten.

Methods the language calls implicitly are called where it calls them: `__len__` by `len`,
`__bool__` by `if x:`, `__eq__` and `__lt__` by comparisons, `__add__` by `+`, `__getitem__` by
`x[i]`, `__contains__` by `in`. When a value may be one of several functions, each is called and the outcomes are
joined.
Calling a generator function (one with a `yield`) does not run its body. It gives
`Iterable[T]`, where `T` is what the body yields for those arguments, worked out without trusting
what anything holds now, since the body runs only when the generator is gone through. Handed
straight to `list`, `sum`, `sorted` and the like, which go through it at once, it is worked out
from the state as it is. A wrong number of arguments
is an error, since the call itself fails; an argument the body cannot use is a warning, since that
fails only when the generator is gone through:

```python
def names(items):
    for item in items:
        yield item.name

names()                      # error: `names` is missing required argument(s): `items`
names([None])                # warning: its elements: missing attribute `name`
```

Calling an `async` function gives `Unknown`, and what its body requires is not required by the call.

A parameter that is called must be callable that way, by the number of arguments and the keywords
used. The same goes for a method called on a parameter:

```python
def apply(func, value):       # (func: Callable[[Unknown], Unknown], value)
    return func(value)

def add(a, b):
    return a + b

apply(add, 1)                 # error: it is called without `b`, which it requires
apply(3, 1)                   # error: it is not callable
```

A parameter that is subscripted, measured with `len`, or used with an operator must define the
method that answers:

```python
def first(seq):               # (seq: Protocol[__getitem__])
    return seq[0]

def double(n):                # (n: Protocol[__rmul__])
    return 2 * n

first(None)                   # error: it does not define `__getitem__`
double(Account())             # error, unless `Account` defines `__rmul__`
```

An operator only shows this when the other operand could not answer instead: `2 * n` does, since
a number answers only for numbers, but `a + b` with two parameters requires nothing of either.

A parameter that `in` looks through (`x in p`) must define `__contains__`, or be iterable:
`None`, a number or a function cannot be passed.

A parameter that is looped over must be iterable, and how the loop uses each element is what the
elements must provide:

```python
def total_x(points):          # (points: Iterable[Protocol[x]])
    total = 0
    for point in points:
        total += point.x
    return total

total_x(None)                 # error: it is not iterable
total_x([Empty()])            # error: its elements: missing attribute `x`
```

A lambda is a function like any other, and a comprehension is a loop that collects what each
iteration produces, so both are followed and checked:

```python
def xs(shapes):                    # (shapes: Iterable[Protocol[x]]) -> list[Unknown]
    return [shape.x for shape in shapes]

sorted(points, key=lambda point: point.x)   # list[Point]
```

A call a method makes through `self` is checked against the class's own method, and against
any replacement of it in a subclass:

```python
class Report:
    def heading(self, level): ...
    def render(self):
        return self.heading()     # error: `heading` is missing required argument(s): `level`
```

So is one in a function or lambda nested in the method, where `self` is still the method's
(`def decorator(f): self.register(f)`), unless the nested function or the method binds `self` to
something else.

A call is also followed with the arguments it is given, and if the function fails for them
on every path, the call is an error, with the line that raises:

```python
def describe(shape, verbose):
    if verbose:
        return shape.y
    return shape.x

describe(Point(1), True)      # error: this call fails: `Point` has no attribute `y`
describe(Point(1), False)     # fine
describe(Point(1), flag)      # not reported: it may fail or may not
```

Two positional arguments that are each named after the parameter the other is passed as were
likely swapped. Nothing goes wrong that can be shown, so it is a warning
(`type::swapped-arguments`):

```python
def has_keywords(func, sigspec=None): ...

def check(func, sigspec):
    has_keywords(sigspec, func)   # warning: the arguments to `has_keywords` look swapped
```

Only a name or an attribute (`self.sigspec`) is read as named, and only when both arguments
are. Not for a pair that names two ends of one relation, which is often passed either way on
purpose, to undo or for the mirror image: `old_model` and `new_model`, `source` and `target`,
`left` and `right`, `a` and `b`.

## Type annotations

An annotation is taken on trust, and what rests on it is labelled. Python does not enforce
annotations, so an argument that does not fit one is a warning (`type::annotation`), not an
error, and so is anything worked out from a declared type:

```python
def double(n: int) -> int:
    return n * 2

double("ab")                  # warning: `Literal["ab"]` is passed as `n`, which is declared `int`
double(None)                  # error: it does not define `__mul__` (the body proves this one)
```

A function whose body is `...` and that declares what it returns is a declaration: calling it
gives the declared type, and an instance it gives has the attributes its class declares.

```python
class Car:
    wheels: int

def load(path: str) -> Car: ...

reveal_type(load("a").wheels)   # int (declared)
```

`signatures` shows annotations as written. A call the checker follows gives what the body
returns; one it does not follow gives what the function is declared to return. Errors stay what
can be proven, so `check` exits with 1 only for those.

## Collections

A tuple is tracked element by element (`tuple[Literal[1], Literal["a"]]`), so indexing, unpacking
and `len` are exact and an out-of-range index is an error. Lists, sets and dicts are tracked by
the join of everything put into them, and never by length:

```python
names = []                   # list[Never]
names.append("ann")          # list[Literal["ann"]]
names.append("bob")          # list[str]

shapes = [Point(1, 2), Flat(1)]
for shape in shapes:
    slope(shape)             # error: missing attribute `y` when it is `Flat`
```

Like an instance, a list, set or dict is held by reference, so a change made through a second name, or
by a function it is passed to, is seen by every holder. After an element is removed the collection
may be empty, so nothing is claimed about its elements. Calling a method the checker does not know
on a collection also resets it to `Unknown`. `keys()`, `values()` and `items()` of a dict give a
view of it (`dict_values[int]`), which shows what the dict holds when the view is gone through,
not when it was made.

## Scopes, aliases and code that is not evaluated

A nested function resolves names in the function around it as that function is when the call
happens, `global` and `nonlocal` assign where they say, and a class body's names are not visible
from its methods. Inferring a definition does not run it: nothing its body does is taken to have
happened, and the body is not assumed to see the values the variables around it hold right now.

When several files are checked together, the ones no other file imports are run first, and each
of the others is run where it is first imported, in the state its importer has made by then.

An instance, list, set or dict is held by reference: what it contains is kept in one place, so two
names for one object change together:

```python
a = Box(1)
b = a
b.v = "changed"
reveal_type(a.v)             # Literal["changed"]
```

Another name for a parameter stands for it while the function is inferred, so how the body uses
that name is what callers must provide, and testing it narrows the parameter:

```python
def label(item):             # (item: None | Protocol[name]) -> Unknown
    current = item
    if current is None:
        return None
    return current.name
```

Once either name is assigned something else, or two paths join that disagree, they are two
variables again.

When an object is handed to code the checker does not evaluate (an imported function, a decorated
one, a generator), that code may do anything to it, so an instance becomes `Unknown` under every
name it has, and a collection may hold anything.
A short list of builtins such as `print` and `len` is known to leave their arguments alone.

A function can be handed over too: by a decorator, by passing it to such code, or as a method of an
object passed to it. It may then run at any time, so every outer name its body reaches is treated
as volatile, and what such a name holds is never known:

```python
@app.route("/")
def index():
    cache.hits += 1

cache = Cache()
reveal_type(cache)           # Unknown: `index` may run, and change it, at any point
```

## Names

A name read where nothing binds it raises `NameError`; a name imported from a file of the project
that does not define it raises `ImportError`. Both are errors:

```python
from shapes import Cirle     # error: `shapes` does not define `Cirle`

def area(shape):
    return sahpe.radius      # error: `sahpe` is not defined
```

Reading an attribute that a module or class of the project does not have is an error too
(`shapes.Cirle`, `Circle.unti()`), unless something may give it the attribute: a base class or
metaclass outside the project, an assignment of an attribute by that name anywhere in the
project, `setattr` with a name that is not written out, or `sys.modules`. A module's
`__getattr__` is followed with the name being read: the read is an error only if it raises on
every path.

A method reading from `self` an attribute that no class the object may be of ever sets gets a
warning: not the class, the classes it inherits from, nor any subclass in the project, in their
bodies, their `__slots__`, or through `self` in their methods. It is a warning because code
outside the project may still set it, on the object or in a subclass of its own; a mixin, a
class with a method that raises `NotImplementedError`, and a class with a base outside the
project are left alone.

For a module of the standard library, which names it has comes from typeshed's stubs, built into
duckproof: `json.laods` and `from json import dumsp` get a warning, since a stub may not list
everything a module has at run time. Its functions and classes are checked against the
signatures in their stubs, and a parameter handed on to one needs what the stub declares, as
far as iterating and calling go:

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
version of Python the code is to run on (see Usage), under typeshed's list of versions:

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
submodule for it.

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
loop. A path ends at `raise`, at an `assert` whose test is false, and at a call that never returns: `sys.exit`,
`exit()`, a function of the project that always raises, or one a stub says returns `NoReturn`. It is not given for a path an exception took out of a `try`, for a loop that did not go
round, or for a read under a later condition (often what makes sure the name was assigned).

The scopes are Python's: a function sees the
functions around it but not a class around it. A file that may bind names unseen (`exec`,
`eval`, `globals()`, a star import from outside the project) is not checked for undefined
names, and nor is the body of a `try` that catches `NameError` or a failed import. Builtins of
Python 2 (`unicode`, `xrange`) are taken to be there, for code written for both, and a branch
only Python 2 takes (`if six.PY2:`, the `else` of `if py3k:`) is not followed at all: the checker
checks for Python 3. `except Error, e:` binds `e`, as Python 2 has it (see Python 2). An annotation
is checked where Python evaluates it: a parameter's or return's, unless the file has
`from __future__ import annotations` (on Python 3.14, which evaluates them only when asked
for, such an error does not raise).

## `try` and `with`

The body of a `try` is followed like any other code. A failure that one of its handlers catches is
not reported, and the body ends there:

```python
try:
    value = config.timeout       # `config` is None: caught, so not an error
except AttributeError:
    value = 30

try:
    connect(host, port, extra)   # error: one argument too many is a TypeError, which nothing here catches
except OSError:
    pass
```

`except AttributeError` catches a missing attribute, `except TypeError` a call that does not fit,
and a bare `except`, `except Exception` or any class that is not a builtin exception catches
everything. A handler starts from wherever the body was left, so what the body bound or changed is
`Unknown` inside it. What a parameter is read for in a `try` with handlers is optional
(`Protocol[name?]`), since a handler may take over. `finally` runs on the way out of a `return`.

`with` runs `__enter__` and `__exit__` of an object of the project. A context manager from a library
outside the project is taken to let exceptions through, so what is wrong in its body is reported,
unless it is called `raises`, `assertRaises...`, `assert_raises`, `suppress` or `ignored`. One that
may catch is left alone: one of several of the project's objects, one of which catches; a parameter;
or a generator of the project written with `@contextmanager` that wraps its `yield` in a `try`.

## Python 2

A file that does not parse as Python 3 is parsed again as Python 2, and kept as that when it
parses better. So is a file with `except Error, e:`, which Python 3.14 reads as catching the
tuple `(Error, e)` but legacy code means as `except Error as e:`: when the second name is
written as a variable is (`e`, `self.error`, `(a, b)`), not as a class is, so that
`except ValueError, TypeError:` stays Python 3.14's. Its Python 2 forms are read as the Python 3 code that does the same, and the file
is checked like any other:

```python
class Point(object):
    def shifted(self, (dx, dy), scale=1):   # a parameter named `(dx, dy)`, unpacked in the body
        return Point(self.x + dx * scale, self.y + dy * scale)

    def show(self, out=sys.stdout):
        print >>out, "point:", `self`       # print("point:", repr(self), file=out)
        print self.nmae                     # warning: `Point` never sets `nmae`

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

## Statements that are not modelled

`match`, `del`, `async` statements and the like still run, so everything such a statement may
rebind, or whose attributes or items it may assign, becomes `Unknown` afterwards. If it can run code
(it contains a call or a definition), so does every object it reads, a class included: what the
class has is not known anywhere afterwards. Unpacking into nested tuples
(`for i, (key, value) in enumerate(pairs)`), `a = b = v`, `assert` (code after it sees its test
hold, as Python runs without `-O`) and a loop's `else` are modelled.

## Coverage

[COVERAGE.md](COVERAGE.md) lists what is modelled and what is not, feature by feature, along with
the known hazards, the measurements on a real project, and what to work on next.
