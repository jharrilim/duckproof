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
