---
title: What it finds
description: The bugs duckproof reports that pyright, mypy, pylint and ruff do not, and the ones they report too.
---

duckproof is a bug finder. It follows calls into the functions they reach, with the values they are
given, and reports the lines that fail. It is not a type checker: it doesn't check that annotations agree
with each other, and finding nothing doesn't mean the code is right.

There are two reasons to use it: it finds a few kinds of bug that other tools miss, and it gives a much
shorter list of the ones they share.

## Bugs only duckproof reports

Of 487 mistakes planted in toolz and peewee, each of which breaks the project's tests, 24 are reported by
duckproof and by none of pyright, mypy (also with `--check-untyped-defs`), pylint and ruff. These are all
of them, by kind. Nearly all depend on a value handed to a function with no annotations, where the other
tools accept anything.

### `None` passed to a function that uses it (14)

`qesc` in peewee has no annotations. duckproof reads that it needs something with a `replace`:

```python
def qesc(s, q='"'):
    return s.replace(q, q + q)

qesc(None)
```

```text wrap
peewee.py:4482:65: error[type::duck-constraint]: `None` cannot be passed as `s`: missing attribute `replace`; peewee.py:162:12: `s.replace` is read here
```

### Two arguments the wrong way round (4)

Reported as an error when the function can't use them that way. In toolz:

```python
def _get_factory(f, kwargs):
    factory = kwargs.pop('factory', dict)
    ...

factory = _get_factory(kwargs, merge)   # was (merge, kwargs)
```

```text wrap
toolz/dicttoolz.py:35:36: error[type::duck-constraint]: `() -> Unknown` cannot be passed as `kwargs`: missing attribute `pop`; toolz/dicttoolz.py:12:15: `kwargs.pop` is read here
```

Most swapped arguments are not caught: 4 of the 50 planted.

### A callback called with the wrong arguments (2)

The function that makes the call can't know what it was given. duckproof follows the call that passes it:

```python
def pipe(data, *funcs):
    for func in funcs:
        data = func(data, None)         # was func(data)
    return data

pipe(1, inc)
```

```text wrap
toolz/tests/test_functoolz.py:809:12: error[type::failing-call]: this call fails: `inc` takes 1 positional argument(s) but 2 were given; toolz/functoolz.py:720:16: raised here
```

### An attribute missing from an object made elsewhere (3)

`module_info` in toolz is a `dict` built in the module and passed in as a default. `OP` in peewee is a `dict` that gives
its keys as attributes, so a misspelled operator is only wrong because of what was put in it:

```text wrap
toolz/__init__.py:22: error[type::failing-call]: this call fails: `dict` has no attribute `items_x`
peewee.py:355: error[type::missing-attribute]: `attrdict` has no attribute `LIKE_x`
```

### A property left without its setter (1)

Rename one of the functions of a property, and the assignment to it far below fails:

```text wrap
peewee.py:8032:22: error[type::missing-attribute]: property `_pk` of `Model` has no setter; note: setting it raises `AttributeError`
```

### In released code

These bugs are rare in a release, because running the code once shows them. In 132 PyPI packages we found
two that none of the other four tools report, not counting code that fails on purpose or that a test already marks
as broken:

- **NLTK 3.10.4**, `nltk/draw/cfg.py:181`: `CFGEditor(parent)` without a grammar makes an empty one, and
  the grammar's constructor takes the `min` of nothing, two calls further in. It raises `ValueError`.
- **pypdf 7.4.2**, `generic/_image_xobject.py:874`: the text for an error message reads an attribute of
  `x_object` in the branch where it is `None`.

They are much more common in code that was just changed, which is what the planted mistakes stand for.

## Bugs the others report too

Most of what duckproof finds in released packages, pyright reports as well: on the 44 packages of the
[comparison](../contributing/comparison/#false-alarms-on-code-that-works), 97 of its 108 errors are on
lines where pyright also gives an error. The difference is what surrounds them. On those packages pyright
gives 71,704 errors, and nearly all of them are about code that runs fine. On NLTK:

| | errors | the bugs found by duckproof among them |
| --- | --- | --- |
| duckproof | 9 | 9 |
| pyright | 3,052 | 8 |

These are the undefined and unassigned names, the misspelled attributes, the wrong number of arguments
and the names that an import doesn't find. Broken `%` formats, which pyright leaves to others, ruff
reports by default, and mypy and pylint too.

## What it misses

- **Most code that depends on a caller nobody shows.** With no call to follow, a parameter may be
  anything.
- **About a third of the planted mistakes**: 160 of 487. pyright alone finds 32 of those.
- **Libraries outside your project** are not followed, so their objects can be anything.

And it is wrong sometimes: on 44 packages it had never seen, 52% of its errors were about code that
works. If your code is annotated, use pyright as well; together they catch 359 of the 487.
