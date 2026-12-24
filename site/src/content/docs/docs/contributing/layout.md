---
title: Layout
description: How the repository is organized.
---

The root package builds the `duckproof` binary; the pipeline lives in `crates/`, front to back:

| Crate         | Role                                                                          |
| ------------- | ----------------------------------------------------------------------------- |
| `diagnostics` | Diagnostic model shared by every phase, the list of rules (`rules.rs`), plus the full, concise and JSON emitters. |
| `hir`         | Parses with Ruff's parser and lowers to an arena-backed HIR.                  |
| `tycheck`     | `Ty`, scopes, and inference (`infer/` is split by concern: calls, operators). |
| `checker`     | Runs it all: inference, then the lints (`lints/`) over what it found, then ignore comments. |
| `cli`         | The `duckproof` command line.                                                 |

`crates/tycheck/typeshed/` is the standard library part of
[typeshed](https://github.com/python/typeshed), pinned at a commit and built into the binary by
`crates/tycheck/build.rs`; its `README.md` says which commit and how to update it. `crates/tycheck/recorded/stdlib.txt` adds the names CPython 2.7
and 3.4 to 3.15 have that the stubs leave out; `scripts/stdlib-names/update.py` writes it, from one
interpreter of each version. Run that again when the stubs are updated.

Unsupported syntax lowers to `Unsupported` HIR nodes, which infer as `Unknown`. Supporting a new
construct means adding a HIR node, its lowering in `crates/hir/src/lower.rs`, and its rule in
`crates/tycheck/src/infer.rs`.

`infer.rs` has the state of the checker (`TyCheck`), and says for each kind of statement and
expression which method infers it (`infer_statement`, `infer_expression`). Those are under `infer/`,
a file for each part of the language: `statements.rs`, `class_def.rs` and `definitions.rs` (what a
`def` makes, and its body gone through on its own); `expressions.rs`, `displays.rs` and
`operators.rs`; `call.rs` (and `call/`: what is called, making objects, iterating, `isinstance`,
coroutines, calls the stubs describe, calls checked where nothing makes them); `reads.rs`,
`writes.rs` and `lookup.rs` (attributes: read, set, and looked for without running anything);
`flow.rs`, `imports.rs`, `annotations.rs` and so on. Each begins by saying what it is about.

`state.rs` groups what `TyCheck` keeps by what it is about (`Relied`, `Raising`, `Imports` and so on). What
is changed for the length of one piece of work (nothing reported, inside a condition, a flag) goes
through its helpers (`with`, `quietly`, `in_condition`), which put it back.

A function that goes through many cases says which case goes where, and leaves each that takes more
than a few lines to a method of its own.

Every finding is reported by a `Rule` from `crates/diagnostics/src/rules.rs`, which says whether it
is an error or a lint. Adding a rule means a line there, and a row and a section in
[Diagnostics](../../reference/diagnostics/): `tests/rules.rs` fails until they match.

## Where a check goes

A check that depends on the path the code takes (what a name holds here, whether a call raises) is
part of inference, in `crates/tycheck/src/infer/`. All errors are found there, and lints that rest
on the same values.

A check that can be made once everything is known is a lint of its own: a file in
`crates/checker/src/lints/` with a `check` function, listed in `LINTS` in `lints.rs`. It reads the
project through `tycheck::Analysis`, and reports through `Findings`, which takes only rules that
are lints. The `Analysis` cannot be changed, so a lint cannot affect what is inferred. Where it
does not answer what a lint needs, add a method to `crates/tycheck/src/analysis.rs` that answers it
in terms of Python, rather than one that shows a field of the checker.
