---
title: Signatures
description: What duckproof infers each function expects, without reading its body.
---

`duckproof signatures` prints what was inferred for every function instead of what is wrong: one
line per function or method, in source order.

```bash
duckproof signatures path/to/file_or_dir
```

```text
flow.py:17:5: def describe(shape: Protocol[y?, x?], verbose)
flow.py:30:5: def x_or_zero(point: None | Protocol[x])
flow.py:75:5: def pick(flag) -> Point | None
```

This answers "what does this function expect?" for untyped code without reading its body. Here
`describe` needs a `shape` with `x`, or with `y` when `verbose` is set (an attribute marked `?` is
read on only some paths); `x_or_zero` takes `None`, or anything with an `x`; and `pick` returns a
`Point` or `None`. A parameter with no known requirement is printed bare.

The same requirements are what `duckproof check` holds every call to, so a signature is also the
explanation of a [`type::duck-constraint`](../reference/diagnostics/#typeduck-constraint) error.

Every form a requirement or a type can take is listed in the
[signatures reference](../reference/signatures/), and the JSON output in the
[command line reference](../reference/cli/#duckproof-signatures).
