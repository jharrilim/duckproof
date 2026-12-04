---
title: Install
description: Install duckproof from its repository with Cargo.
---

duckproof is written in Rust. With a [Rust toolchain](https://rustup.rs) installed, build it
from the repository:

```bash
cargo install --git https://github.com/jharrilim/duckproof duckproof
```

This puts a `duckproof` binary in Cargo's bin directory (`~/.cargo/bin`), which `rustup` adds to
your `PATH`. The standard library's stubs from typeshed are built into the binary, so there is
nothing else to install, and the code being checked needs no Python environment.

To update, run the same command with `--force`.

Then see [Usage](../usage/) to check a project.
