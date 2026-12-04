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

This answers "what does this function expect?" for unannotated code without reading its body.
An attribute marked `?` is read on only some paths. A parameter with no known requirement is
printed bare, and an unknown return type is left out. Names are qualified like `__qualname__`
(`Point.__init__`, `outer.<locals>.inner`), and a default is shown as `=...`. `*args` and
`**kwargs` stand for the variadic parameters whatever they are called.

`--output-format json` prints `{"signatures": [...], "summary": {"files", "functions"}}`. Each
signature has `file`, `line`, `column`, `name`, `signature` (the text form), `params` (each with
`name`, `constraint`, `has_default` and `keyword_only`), `has_varargs`, `has_kwargs` and `returns`;
`constraint` and `returns` are `null` when unknown.
