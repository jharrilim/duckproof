---
title: try and with
description: What handlers catch and how context managers are followed.
---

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
everything. A handler starts from wherever the body may have been left, so what the body bound or
changed holds, inside it, one of the things it held on the way. What a parameter is read for in a `try` with handlers is optional
(`Protocol[name?]`), since a handler may take over. `finally` runs on the way out of a `return`.

`with` runs `__enter__` and `__exit__` of an object of the project. A context manager from a library
outside the project is taken to let exceptions through, so what is wrong in its body is reported,
unless it is called `raises`, `assertRaises...`, `assert_raises`, `suppress` or `ignored`. One that
may catch is left alone: one of several of the project's objects, one of which catches; a parameter;
or a generator of the project written with `@contextmanager` that wraps its `yield` in a `try`.
