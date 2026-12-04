---
title: Layout
description: How the repository is organized.
---

The root package builds the `duckproof` binary; the pipeline lives in `crates/`, front to back:

| Crate         | Role                                                                          |
| ------------- | ----------------------------------------------------------------------------- |
| `diagnostics` | Diagnostic model shared by every phase, plus the full, concise and JSON emitters. |
| `hir`         | Parses with Ruff's parser and lowers to an arena-backed HIR.                  |
| `tycheck`     | `Ty`, scopes, and inference (`infer/` is split by concern: calls, operators). |
| `cli`         | The `duckproof` command line.                                                 |

`crates/tycheck/typeshed/` is the standard library part of
[typeshed](https://github.com/python/typeshed), pinned at a commit and built into the binary by
`crates/tycheck/build.rs`; its `README.md` says which commit and how to update it.

Unsupported syntax lowers to `Unsupported` HIR nodes, which infer as `Unknown`. Supporting a new
construct means adding a HIR node, its lowering in `crates/hir/src/lower.rs`, and its rule in
`crates/tycheck/src/infer.rs`.
