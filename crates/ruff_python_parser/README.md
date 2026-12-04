# ruff_python_parser, with a Python 2 mode

A fork of Ruff's Python parser, [`ruff_python_parser` 0.0.23](https://crates.io/crates/ruff_python_parser/0.0.23)
(MIT, see `LICENSE`), for duckproof. It adds a mode that parses Python 2 into the AST of the
Python 3 code that does the same, so that the rest of duckproof needs no Python 2 of its own:

| Python 2                         | Parsed as                                           |
| -------------------------------- | --------------------------------------------------- |
| `print x, y` / `print >>f, x`    | `print(x, y)` / `print(x, file=f)`                  |
| `exec code in g, l`              | `exec(code, g, l)`                                  |
| `` `x` ``                        | `repr(x)`                                           |
| `raise E, V` / `raise E, V, T`   | `raise E(V)` / `raise E(V).with_traceback(T)`       |
| `except E, e:`                   | `except E as e:`                                    |
| `def f(a, (b, c)):`              | a parameter named `(b, c)`, unpacked at the start of the body |
| `lambda (k, v): body`            | `lambda <(k, v)>: (lambda k, v: body)(*<(k, v)>)`   |
| `[x for x in 1, 2]`              | `[x for x in (1, 2)]`                               |
| `<>`, `0777`, `10L`, `ur""`      | `!=`, `0o777`, `10`, `r""`                          |
| `async`, `await`, `nonlocal`     | names                                               |
| `"C:\Users"`                     | the same: `\u`, `\U` and `\N` are no escapes in Python 2's `str` (one without `u`) |
| a tab                            | to the next multiple of 8 columns, mixed with spaces as Python 2 allows |

`print` is a name again after `from __future__ import print_function`, and a string without a
prefix is `unicode` after `unicode_literals`. Not parsed: Python 2's
lambdas without a conditional in a list comprehension's iterable
(`[f for f in lambda: 1, lambda: 2]`).

The mode is `ParseOptions::with_python2`, or `parse_unchecked_python2`. Every change is marked
with a `duckproof:` comment, and the rest is Ruff's code as published; to see the changes:

```sh
diff -r ~/.cargo/registry/src/*/ruff_python_parser-0.0.23/src crates/ruff_python_parser/src -x snapshots
```

Ruff's own tests need crates duckproof does not use, and are not run; the fork is tested through
duckproof's tests (`tests/fixtures/python2_project`).
