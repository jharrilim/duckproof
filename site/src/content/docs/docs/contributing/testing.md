---
title: Testing
description: Snapshot tests, and the check against Python itself.
---

```bash
cargo test --workspace
```

End-to-end tests live in `tests/tycheck.rs`. Each fixture in `tests/fixtures/` is checked and its
rendered diagnostics are compared to an [insta](https://insta.rs) snapshot in `tests/snapshots/`;
use `reveal_type(...)` in a fixture to pin an inferred type. Review snapshot changes with
`cargo insta review`, or accept them all with `INSTA_UPDATE=always cargo test`.

`tests/ground_truth.rs` checks the checker against Python itself. It runs every single-file
fixture in real Python and requires each type the checker reveals to admit the value Python has
there, and each error it reports to be on a statement that does raise. The snapshots record what
the checker says; this asks whether it is true. Python comes from [`uv`](https://docs.astral.sh/uv/)
(`uv run --no-project python`); without `uv` the test is skipped with a note.

## Mutation runs

The tests ask whether what the checker says is true; mutation runs ask whether it notices a
mistake. `scripts/mutation/mutate.py` injects one mistake at a time into a copy of a project, of
the kinds an agent makes while editing (an argument dropped or added, a keyword or attribute
misspelt, two arguments swapped, a function renamed where it is defined), and checks each copy.
Run against the project's own tests too, only mistakes that really break something are counted.

```bash
uv run --no-project python -I scripts/mutation/mutate.py <copy>/toolz target/release/duckproof --tests <copy> > toolz.jsonl
uv run --no-project python -I scripts/mutation/summarize.py toolz.jsonl
uv run --no-project python -I scripts/mutation/why.py <copy>/toolz toolz.jsonl
```

`scripts/mutation/rounds.sh` checks the same mutants of toolz, peewee, bottle and Flask in
parallel, each worker on its own copy, and compares two binaries. `quick` takes peewee's 68 (see
[The 68](../history/the-68/)) with its tests rather than all 294, for while a change is worked on;
`full` is for the numbers. A change should catch at least what the binary before it caught.

```bash
MUTANTS=<copies> scripts/mutation/rounds.sh quick target/release/duckproof new old
MUTANTS=<copies> scripts/mutation/rounds.sh full target/release/duckproof new old
```
