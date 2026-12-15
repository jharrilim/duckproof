---
title: Settings
description: Set each lint to error, warn or off in pyproject.toml.
---

duckproof reads its settings from `[tool.duckproof]` in `pyproject.toml`. Without any, every lint
is a warning.

```toml
[tool.duckproof.rules]
"name::maybe-unbound" = "error"
"type::swapped-arguments" = "off"
```

## `[tool.duckproof.rules]`

The level of each lint, by its code. A code has `::` in it, so TOML needs it in quotes.

| Level     | What the lint finds is                                        |
| --------- | ------------------------------------------------------------- |
| `"error"` | reported as an error, so that `duckproof check` exits with 1. |
| `"warn"`  | reported as a warning. This is the default.                   |
| `"off"`   | not reported.                                                 |

[Diagnostics](../diagnostics/) lists every rule and whether it is a lint.

An error has no level. It is proven, so what it reports is a bug in the program, and it cannot be
turned off. Where the same problem is only likely, it is reported by a lint of its own, which can
be: `type::arity` is always reported, and `type::maybe-arity` can be turned off. One finding, of
either kind, can be left out by a [comment](../ignores/) on its line.

A level decides only what is reported. Turning a lint off changes nothing about what is inferred,
nor what any other rule finds.

## Which file is read

The nearest `pyproject.toml`, in the directory that holds every path given or one around it, that
has a `[tool.duckproof]` table. One without that table is passed over. The directory duckproof is
run from does not matter, and the files checked together have one set of settings.

## Settings that cannot be used

A rule that does not exist, a level that does not, an error given a level, or a setting duckproof
does not know stops the check, which exits with 2. Nothing is checked, so a misspelled setting
never looks as if it had worked.

```text
error: pyproject.toml:2:1: `type::arity` is an error, which is proven and has no level; where it is only likely it is `type::maybe-arity`, which has one
```
