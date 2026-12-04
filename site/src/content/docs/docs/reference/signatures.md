---
title: Signature format
description: How to read the signatures duckproof infers, and every kind of requirement and type they show.
---

`duckproof signatures` prints one line per function or method, in source order. This page says
how to read one. For how to run it, see the [command line reference](../cli/#duckproof-signatures);
for what it is for, see [Signatures](../../signatures/).

```text
shapes.py:10:5: def slope(coords: Protocol[x, y])
shapes.py:20:5: def x_or_zero(point: None | Protocol[x])
shapes.py:74:5: def maybe(flag) -> Point | None
```

## The line

```text
path:line:column: def name(parameters) -> return
```

| Part | What it shows |
| ---- | ------------- |
| `path:line:column` | Where the function's name is defined. |
| `name` | The qualified name, as Python's `__qualname__` has it: `Point.moved`, `outer.<locals>.inner`. |
| `parameters` | Each parameter, in order, with what the body requires of it. |
| `-> return` | The return type. Left out when it is not known. |

## Parameters

| Written | Meaning |
| ------- | ------- |
| `x` | Nothing known is required of `x`. |
| `x: Protocol[a]` | What the body requires of `x`: a *requirement*, below. |
| `x: int` | `x` is annotated; the annotation is shown as written, in place of a requirement. |
| `x=...` | `x` has a default. Defaults are not shown. |
| `x: Protocol[a] = ...` | `x` has a requirement or an annotation, and a default. |
| `*args`, `**kwargs` | The variadic parameters, under their own names. |
| `*` | The parameters after it are keyword-only (a bare `*` in the definition). |

`self` and `cls` are parameters like any other, so a method shows what it reads from `self`:

```text
shapes.py:6:9: def Point.moved(self: Protocol[x, y], dx, dy=...)
shapes.py:85:5: def connect(host: Protocol[lower: Callable[[], Unknown]], *, port=..., timeout)
```

## Requirements

A requirement is what an argument must provide for the body to work on it. It is worked out from
how the body uses the parameter, following control flow: only what every completing path needs
is required.

| Requirement | The argument must | Inferred from |
| ----------- | ----------------- | ------------- |
| `Protocol[a, b]` | have the attributes `a` and `b` | `p.a` and `p.b` read on every path |
| `Protocol[a, b?]` | have `a`; `b` is read on only some paths | `p.b` under an `if` |
| `Protocol[run: Callable[[int], Unknown]]` | have a method `run` that can be called that way | `p.run(1)` |
| `Protocol[__getitem__]` | define `__getitem__` | `p[0]` |
| `Protocol[__len__]` | define `__len__` | `len(p)` |
| `Protocol[__contains__]` | define `__contains__` | `x in p` |
| `Protocol[__rmul__]` | define the operator method that answers | `2 * p`, where the number cannot answer for it |
| `Iterable[T]` | be iterable, with elements that meet `T` | `for item in p:` |
| `Callable[[A, B], R]` | be callable with those positional arguments | `p(a, b)` |
| `Callable[[A, key=...], R]` | be callable with those positional and keyword arguments | `p(a, key=k)` |
| `None \| Protocol[a]` | be `None`, or have `a` | a path that handles `None` before reading `p.a` |

Requirements nest: `Iterable[Protocol[x]]` is an iterable whose elements have `x`. An operator
between two parameters (`a + b`) requires nothing of either, since either one could answer for it.
A read under `hasattr(p, "a")` or an `isinstance` test is guarded, and not required.

A method called on the parameter, or a function it is handed to, may set attributes on it, so
what is read from it afterwards is optional: the argument need not have it yet.

```python
def finish(job):
    job.close()        # may set `job.result`
    return job.result
```

```text
jobs.py:1:5: def finish(job: Protocol[close: Callable[[], Unknown], result?])
```

```text
shapes.py:26:5: def total_x(points: Iterable[Protocol[x]])
shapes.py:41:5: def run(job: Protocol[start: Callable[[int, retries=...], Unknown]])
shapes.py:45:5: def first(seq: Protocol[__getitem__])
shapes.py:49:5: def double(n: Protocol[__rmul__])
```

## Types

Return types, and the types inside requirements, are written as Python's typing writes them,
with values kept as exact as they are known:

| Type | Meaning |
| ---- | ------- |
| `Literal[42]`, `Literal["a"]`, `Literal[True]` | A value known exactly. |
| `int`, `float`, `str`, `bool`, `None` | A value of that type, not known exactly. |
| `tuple[Literal[1], Literal["a"]]` | A tuple, element by element. `tuple[()]` is the empty tuple. |
| `list[T]`, `set[T]`, `dict[K, V]` | A collection holding the join of everything put into it. |
| `dict_keys[T]`, `dict_values[T]`, `dict_items[T]` | A view of a dict. |
| `Point` | An instance of a class of the project. |
| `type[Point]` | The class itself. |
| `pathlib.Path`, `inspect.Parameter` | An object of a class of the standard library. |
| `module[json]` | A module. |
| `(x: Protocol[a]) -> Unknown` | A function of the project, with its parameters' requirements. |
| `Iterable[T]` | What a generator function gives: its body yields `T`. |
| `A \| B` | Either one, such as `Point \| None` from a function that returns one or the other. |
| `Never` | Nothing: an empty collection's elements, or code that never completes. |
| `Unknown` | Not known. Compatible with everything, so never the cause of an error. |

```text
shapes.py:53:5: def size(things: Protocol[__len__]) -> int
shapes.py:61:5: def names(people: Iterable[Protocol[name]]) -> Iterable[Unknown]
shapes.py:66:5: def answer() -> Literal[42]
shapes.py:70:5: def pair() -> tuple[Literal[1], Literal["a"]]
shapes.py:93:5: def outer() -> (node: Protocol[children]) -> Unknown
```

## Return types

The return type is what the function's body returns, worked out from the definition alone. When
it depends on the arguments it is usually `Unknown`, and left out; a call is more exact, since it
re-runs the body with the arguments it is given. When the function is annotated, the annotation
is shown as written instead:

```text
shapes.py:89:5: def scaled(value: float, factor: int = ...) -> float
```

## JSON

`--output-format json` gives the same, split into fields: each parameter's `constraint` (the
requirement) and `annotation` apart, and `returns` and `returns_annotation` apart. See the
[command line reference](../cli/#duckproof-signatures).
