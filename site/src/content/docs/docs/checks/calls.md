---
title: Calls and methods
description: How calls are matched, checked and followed, and what a parameter's use requires.
---

## Matching arguments

Arguments are matched to parameters as Python does it: by position, by keyword, with defaults,
keyword-only parameters, `*args` and `**kwargs`. A call that does not fit is reported, and one
that does is checked against the duck constraints and then evaluated. A default is
evaluated once, when the `def` runs, as Python does. An error on a call says that the call fails if it is made, not that the line
makes it: `flag and read(None)` is reported whatever `flag` is. Only [`type::failing-call`](../../reference/diagnostics/#typefailing-call) also
claims the call is reached. A call that fails on some paths through what it calls, but not on
every one, gets a [`type::may-fail`](../../reference/diagnostics/#typemay-fail) warning:

```python
def describe(item, verbose):
    if verbose:
        return item.name
    return "item"

describe(None, True)         # error: this call fails: `None` has no attribute `name`
describe(None, flag)         # warning: this call may fail
```

So are calls of builtin functions and of the methods of builtin values, against every signature
they have on any version of Python 3:

```python
names = []
names.append("a", "b")       # error: it takes at most 1 positional argument(s), but 2 were given
len()                        # error: it is missing `obj`
```

Three that Python 2 takes more for (`list.sort`, `sorted` and `str.translate`) get a warning.

A call through `super()` is checked in the method it is written in, once every class is known. What
it reaches depends on the object, which may be of a class that inherits from others besides, so it
is reported where none of the methods it may reach takes it:

```python
class Session:
    def __init__(self, url): ...

class Client(Session):
    def __init__(self, url):
        super().__init__(url, retries=3)   # error: `__init__` got an unexpected keyword argument `retries`
```

The method of a standard library class counts too: an error for a builtin (`Exception`, `dict`), a
warning for any other. Arguments that would reach `object` are not reported, since a class written
to be one of several bases passes on what it does not use.

## Methods with decorators

What a decorator makes of a method does not change what the method's body is given, so calls made
through `self` in a property, a cached property or a context manager are checked as in any other
method:

```python
class Client:
    def look(self, name):
        return name

    @property
    def first(self):
        return self.look()   # error: `look` is missing required argument(s): `name`
```

That is an error where the decorators are known to pass the object on: `property` and its
`setter`, `getter` and `deleter`, `functools.cached_property`, `contextlib.contextmanager` and
`asynccontextmanager`, `abc.abstractmethod`, `typing.override` and `typing.final`, under whatever
name they are imported. With any other decorator, a first parameter named `self` is taken to be the
object, and what is found is a warning.

In a class method, `cls` is taken to be the class or one that inherits from it: calls of its methods
and of the class itself get a warning, and nothing is said of its other attributes, which another
class may have or replace.

## Calls to functions defined later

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

## Methods and classes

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

## Decorators

A decorator is called like any other value (a function, a bound method such as `registry.add`, a
class, an instance with `__call__`), and what it returns is what the decorated name holds. The
decorators are evaluated before anything else of the definition, and the name is bound once they
have all been applied, so `@rule(...)` on a method named `rule` is the `rule` from outside. One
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

Assigning a property runs its setter, so the object holds afterwards what the setter gave it. Assigning
one that has no setter is an error.

## Implicit methods, generators and async

Methods the language calls implicitly are called where it calls them: `__len__` by `len`,
`__bool__` by `if x:`, `__eq__` and `__lt__` by comparisons, `__add__` by `+`, `__getitem__` by
`x[i]`, `__contains__` by `in`. When a value may be one of several functions, each is called and the outcomes are
joined.
Calling a generator function (one with a `yield`) does not run its body. It gives
`Iterator[T]`, where `T` is what the body yields for those arguments, worked out without trusting
what anything holds now, since the body runs only when the generator is gone through (what is
yielded out of an argument is `Unknown`). Handed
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

Calling an `async` function gives a coroutine, which holds the function and what it was given. Its
body runs where the coroutine is awaited, there or later, or handed to `asyncio.run`, and what it
returns is what the `await` gives. A coroutine has nothing of what its body returns, so a missing
`await` shows where the result is used:

```python
async def load():
    return {"a": 1}

async def main():
    load()                   # warning: the coroutine `load` makes is never awaited
    load().get("a")          # error: `coroutine` has no attribute `get`
    (await load()).get("a")  # fine: 1
```

What its body requires of an argument is not required by the call, but where the body runs and
fails, the `await` does.

## What a parameter's use requires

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

## Calls through self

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

## Following a call

A call is also followed with the arguments it is given, and if the function fails for them
on every path, the call is an error, with the line that raises:

```python
def describe(shape, verbose):
    if verbose:
        return shape.y
    return shape.x

describe(Point(1), True)      # error: this call fails: `Point` has no attribute `y`
describe(Point(1), False)     # fine
describe(Point(1), flag)      # warning: this call may fail
```

## Swapped arguments

Two positional arguments that are each named after the parameter the other is passed as were
likely swapped. Nothing goes wrong that can be shown, so it is a warning
([`type::swapped-arguments`](../../reference/diagnostics/#typeswapped-arguments)):

```python
def has_keywords(func, sigspec=None): ...

def check(func, sigspec):
    has_keywords(sigspec, func)   # warning: the arguments to `has_keywords` look swapped
```

Only a name or an attribute (`self.sigspec`) is read as named, and only when both arguments
are. The pairs left alone are listed under
[`type::swapped-arguments`](../../reference/diagnostics/#typeswapped-arguments).
