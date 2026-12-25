---
title: Errors and lints
description: Errors are what can be proven; lints are likely mistakes, labelled as such.
---

duckproof reports two kinds of finding, and keeps them apart so that a reader, or an agent, can
tell "Python will raise here" from "this looks wrong".

## Errors

An error is what can be proven from the code: a call that does not fit the function, a value the
body cannot use, a name nothing binds. Python raises when the code runs that way.

A call is followed with the arguments it is given. If the function fails for them on every
path, the call is an error, and the related locations lead through the calls on the way to the line that
raises, as a traceback does:

```python
def describe(item, verbose):
    if verbose:
        return item.name          # raised here
    return "item"

describe(None, True)              # error: this call fails: `None` has no attribute `name`
describe(None, False)             # fine: Literal["item"]
```

An error on a call says that the call fails if it is made, not that the line makes it:
`flag and read(None)` is reported whatever `flag` is. Only `type::failing-call` also claims the
call is reached.

What is checked is the program that is there. A method that reads an attribute nothing sets is an
error (`type::unset-attribute`), called or not, and so is reading one from an object `isinstance`
found to be of the class: that code nobody can see might set it, or that the
program sets it after the read, does not make the read work.

## Lints

A lint is a likely mistake that cannot be proven. It is printed as a `warning`, and given for:

- a call that fails on some paths through what it calls, but not on every one
  (`type::may-fail`);
- two arguments that look swapped (`type::swapped-arguments`);
- anything resting on an annotation or a typeshed stub, which Python does not enforce
  (`type::annotation`, and the `maybe-` form of an error, such as `type::maybe-arity`);
- an attribute read from `self` that no class ever sets, where the program itself gives a reason to
  think an object may have it all the same: it sets attributes there under names worked out as it
  runs, say (`type::maybe-unset-attribute`).

```python
describe(None, flag)              # warning: this call may fail

def has_keywords(func, sigspec=None): ...

def check(func, sigspec):
    has_keywords(sigspec, func)   # warning: the arguments to `has_keywords` look swapped
```

A project can [set each lint](../reference/settings/) to be an error, a warning, or off. An error
cannot be turned off: what it reports is a bug. Where duckproof is wrong about one line, or the
line fails on purpose, a [comment](../reference/ignores/) there leaves that finding out.

## Nothing at all

What the checker does not model is `Unknown`, which is compatible with everything. A base class
from a library, a metaclass, or a decorator it cannot see through may do anything, so nothing is
said about them. Silence means nothing could be shown, not that the code is right.

## Every code

The [diagnostics reference](../reference/diagnostics/) lists every code, whether it is an
error or a lint, when it is left out, and an example of each. No code is both: a problem that can
be either has one for each.

## Exit codes

`duckproof check` exits with 1 only when there are errors, or lints the project
[sets](../reference/settings/) to `"error"`. Any other lint is printed but leaves the
exit code at 0, so it never fails a build on its own. A file that could not be read gives 2.
