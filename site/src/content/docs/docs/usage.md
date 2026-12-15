---
title: Usage
description: Check a project, set the target Python version, and choose how findings are printed.
---

## Check a project

```bash
duckproof check path/to/file_or_dir
```

The files given are checked together as one project, so imports between them are followed: a
function imported from another file is called with the caller's arguments, in its own module's
scope, and an error about it points back into its file. A file's module name comes from its path,
starting at the nearest ancestor directory that has no `__init__.py`. Anything imported from
outside the files given (installed packages) is `Unknown`; the standard library is described by
[typeshed's stubs](../checks/names/#the-standard-library), which are built into duckproof.

Diagnostics go to stdout and a one-line summary to stderr. The exit code is 0 when there are no
errors, 1 when there are, and 2 when a file or the settings could not be read. Warnings never
change the exit code; see [Errors and lints](../errors-and-warnings/).

## Set the lints

In `pyproject.toml`, each lint can be an error, a warning (the default) or off:

```toml
[tool.duckproof.rules]
"name::maybe-unbound" = "error"
"type::swapped-arguments" = "off"
```

Errors are proven, and cannot be turned off. See [Settings](../reference/settings/).

## Leave out one finding

Where duckproof is wrong, or the code fails on purpose, say so on the line, with the rule and why:

```python
shell = get_ipython()  # duckproof: ignore[name::undefined] IPython provides it
```

The comment is reported once nothing needs it. See [Ignore comments](../reference/ignores/).

## Target Python version

`--python-version 3.11` says which version of Python the code is to run on. An import of a
module of the standard library that version does not have gets a warning (`import cgi` on 3.13,
`import tomllib` on 3.10). The default is the newest version typeshed's stubs know of, and on
Python 2, which they do not cover, nothing is said. `--python-version 2.7` also makes all the
code Python 2, whose imports may be implicitly relative (see [Python 2](../checks/python-2/)).

## Why something is not known

`--why` makes `reveal_type` explain an `Unknown`: for each object in what it shows that was given
up on, where it happened, what did it (handed to code that is not followed, a call taken from its
summary, a loop that had not settled) and through which calls. See
[`--why`](../reference/cli/#--why).

## Output formats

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

The JSON document's fields, and every other option, are in the
[command line reference](../reference/cli/). What each code means is in the
[diagnostics reference](../reference/diagnostics/).

To see what was inferred rather than what is wrong, use
[`duckproof signatures`](../signatures/).
