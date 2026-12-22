---
title: Command line
description: Every command, argument and option of duckproof, what it prints, and how it exits.
---

## Synopsis

```text
duckproof check [--output-format full|concise|json] [--python-version X.Y] [--why] [PATHS]...
duckproof signatures [--output-format text|json] [PATHS]...
duckproof help [COMMAND]
duckproof --help | --version
```

## Global options

| Option            | Meaning                                                                    |
| ----------------- | -------------------------------------------------------------------------- |
| `-h`, `--help`    | Print help: `-h` a summary, `--help` the full text. Every command takes it. |
| `-V`, `--version` | Print the version, such as `duckproof 0.1.0`.                              |

## Paths

Both commands take any number of paths, and default to `.`, the current directory.

- A file is checked as given, whatever its extension.
- A directory is searched for `.py` files, in sorted order, skipping any directory whose name
  starts with `.`, and `__pycache__`, `node_modules` and `venv`.
- A file reached twice, directly and through its directory, is read once.

All the files found are checked together as one project, so imports between them are followed.
A file's module name comes from its path, starting at the nearest ancestor directory that has no
`__init__.py`.

A file that is not UTF-8 is read as its coding declaration says when that is Latin-1
(`# -*- coding: latin-1 -*-`, on the first or second line), and with what is not UTF-8 replaced
otherwise.

## `duckproof check`

Type-checks the files and prints what is wrong. Each lint is reported as the project's
[settings](../settings/) say. Diagnostics go to stdout, and a one-line summary
to stderr:

```text
Checked 4 file(s), found 2 error(s)
```

### `--output-format <FORMAT>`

How diagnostics are printed. The default is `full` when stdout is a terminal and `concise`
otherwise, so a pipe, a file or an agent gets one line per diagnostic.

| Format    | Output                                                                     |
| --------- | -------------------------------------------------------------------------- |
| `full`    | Source snippets with underlined spans and notes, for reading in a terminal. |
| `concise` | One line per diagnostic.                                                    |
| `json`    | One JSON document with every diagnostic and a summary.                     |

Colors are used only on a terminal, and never when the `NO_COLOR` environment variable is set.

A `concise` line is `path:line:column: severity[code]: message`, followed by each related
location (`; path:line:column: message`) and each note (`; note: ...`), so it needs no second
lookup:

```text
slope.py:18:7: error[type::duck-constraint]: `Flat` cannot be passed as `coords`: missing attribute `y`; slope.py:12:11: `slope` requires `coords` to be `Protocol[x, y]`
```

The `json` document:

```json
{
  "diagnostics": [
    {
      "file": "slope.py",
      "code": "type::duck-constraint",
      "severity": "error",
      "message": "`Flat` cannot be passed as `coords`: missing attribute `y`",
      "range": { "start": { "line": 18, "column": 7 }, "end": { "line": 18, "column": 15 } },
      "related": [
        {
          "file": "slope.py",
          "message": "`slope` requires `coords` to be `Protocol[x, y]`",
          "range": { "start": { "line": 12, "column": 11 }, "end": { "line": 12, "column": 17 } }
        }
      ],
      "notes": []
    }
  ],
  "summary": { "files": 1, "errors": 1, "ignored": 0 }
}
```

| Field      | Meaning                                                                   |
| ---------- | ------------------------------------------------------------------------- |
| `file`     | The path, as it was found.                                                |
| `code`     | The diagnostic's code; see [Diagnostics](../diagnostics/).                |
| `severity` | `error`, `warning` or `info`.                                             |
| `message`  | What is wrong.                                                            |
| `range`    | Where: `start` and `end`, each a `line` and `column`.                     |
| `related`  | Other locations that explain it, each with `file`, `message` and `range`. |
| `notes`    | Further explanation, such as why a finding is a warning.                  |

Lines and columns are 1-based, columns count characters, and a range's `end` is exclusive.
`summary.errors` counts errors only, and `summary.ignored` the findings left out by an
[ignore comment](../ignores/).

### `--python-version <X.Y>`

The version of Python the code is to run on, such as `3.11` or `2.7`. An import of a module of the
standard library that version does not have gets a warning
([`import::missing-module`](../diagnostics/#importmissing-module)). The default is the newest
version typeshed's stubs know of. On Python 2, which the stubs do not cover, nothing rests on
them, and `2.7` also makes all the code [Python 2](../../checks/python-2/), whose imports may be
implicitly relative. A major version other than 2 or 3 is refused.

### `--why`

Explains what is not known. Each `reveal_type` then also says, for every object in what it shows
that the checker gave up on, where that happened, why, and through which calls it was reached,
nearest first, up to four. Up to three causes are shown for one `reveal_type`. The reasons are:

| Reason                                     | What happened                                                                 |
| ------------------------------------------ | ----------------------------------------------------------------------------- |
| handed to code that is not followed        | Passed to, or reached by, code the checker does not follow.                   |
| changed by a call not followed, as far as its summary says | A call cut short by the limit on work, or not followed, applied as its summary says; what follows says which part of the summary. |
| changed by a function that may run without being followed | A function handed on may run at any time.                     |
| changed by a loop that had not settled after 8 passes | Everything the loop could change is given up on.                   |
| changed by a statement of the module cut short by the limit on work | What the statement did is not known.             |

When `reveal_type` is given an attribute of a class, or of an object of one (`User._meta`), it also
says why that class is not taken to be as its definition says: it, or a class it inherits from,
was changed in a way not followed, handed to code that is not followed, or given attributes under
names not known, or what it holds under the name was given up on, with where and why. A callee
not known says what was called and what it was read from (`read from \`AutoField | Literal[False]\``).

Where an object is only declared to be of a class of the project (an annotated parameter, or
`self` in a method), what it holds under the name is what the class's methods give it, and
`reveal_type` says, where that is not known, what keeps it from being: no method sets it; a
method gives it a parameter that is not annotated, or something not known; it is set on an
object not known elsewhere, which may be one of the class; a method sets attributes under names
not known; it is changed by an operator; it is only ever given `None`; or the class declares it
with an annotation that says nothing known. With `--why`, every method is also gone through as
it is declared, for what it reveals only: what is found is the same as without it.

A variable that holds a value not known (rather than an object given up on) says where it was
given it: what was called there and what that was (`calling \`.load()\` of \`Store\``: a method
of the project, which gave nothing known), or what an attribute was read from, back through the
variables and calls it came from, up to three steps, ending at a parameter not annotated or a
name not known where there is one.

A module variable read as not known, by name or as `module.name`, says what made it so and
where: its module's namespace handed to code that is not followed (`exec(code, globals())`), a
function that may rebind it handed on, another program that wrote it, and so on. Read in a
function checked on its own, a name the module binds more than once says that instead: the
function may run when it is bound to something else.

A chain of calls starts at the class or function statement that ran the code (a metaclass, a
decorator), or, in another module, where that module was imported.

A call not followed says why it was not (its limit on work ran out, its summary did not settle
or reaches too much, it has none), and a function run without being followed is named. A value
given up on because it was set on an object given up on before is shown with that object's
record too, where and why, up to three deep.

Where paths join, an object one of them gave up on is said to be given up on where that path did
it. A value that is `Unknown` and is not an object (what code not followed returned) is said to be
one; where everything known was given up on at once before it on its path (by a loop that had not
settled, say), which also forgets what every variable holds, that place is marked as where it may
have been forgotten. Run on code that is not followed in full, as a test or a probe file with `reveal_type` in it:
it makes checking about 5% slower, and changes nothing else.

### Exit status

| Code | Meaning                                  |
| ---- | ---------------------------------------- |
| `0`  | No errors. There may be warnings.        |
| `1`  | At least one error, or a lint [set to `"error"`](../settings/). |
| `2`  | A path, a file or the [settings](../settings/) could not be read. |

## `duckproof signatures`

Prints what was inferred for every function instead of what is wrong: one line per function or
method, in source order, to stdout, and a summary to stderr:

```text
Inferred 9 signature(s) in 1 file(s)
```

How to read a signature is in the [Signatures reference](../signatures/).

### `--output-format <FORMAT>`

| Format | Output                                                     |
| ------ | ---------------------------------------------------------- |
| `text` | `path:line:column: def name(...)`, one per line. The default. |
| `json` | One JSON document with every signature and a summary.     |

The `json` document is `{"signatures": [...], "summary": {"files", "functions"}}`. Each
signature has:

| Field                | Meaning                                                                 |
| -------------------- | ----------------------------------------------------------------------- |
| `file`, `line`, `column` | Where the function's name is defined.                               |
| `name`               | The qualified name, as `__qualname__` has it.                           |
| `signature`          | The signature as the `text` format prints it.                           |
| `params`             | Each parameter, with `name`, `constraint`, `annotation`, `has_default` and `keyword_only`. |
| `has_varargs`, `has_kwargs` | Whether it takes `*args` and `**kwargs`.                         |
| `returns`            | The return type inferred from the definition.                          |
| `returns_annotation` | What the function is declared to return, as written.                    |

`constraint` and `returns` are `null` when unknown, and `annotation` and `returns_annotation` when
there is no annotation.

`signatures` does not take `--python-version`; it uses the newest version.

### Exit status

`0`, or `2` when a path or file could not be read.
