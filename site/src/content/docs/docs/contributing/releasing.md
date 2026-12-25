---
title: Releasing
description: Building the package for PyPI by hand, and publishing it.
---

The package is the `duckproof` binary in a wheel, one for each platform, and the source for the
rest. [maturin](https://www.maturin.rs) makes them from `pyproject.toml`; the version is the one in
`Cargo.toml`. All of it is built on one machine: Zig stands in for the linkers of the others.

```bash
rustup target add {x86_64,aarch64}-unknown-linux-gnu {x86_64,aarch64}-apple-darwin
rm -rf target/dist

uvx maturin sdist --out target/dist
for target in {x86_64,aarch64}-unknown-linux-gnu; do
  uvx --with ziglang maturin build --release --zig --compatibility manylinux_2_17 --target $target --out target/dist
done
for target in {x86_64,aarch64}-apple-darwin; do
  uvx --with ziglang maturin build --release --zig --target $target --out target/dist
done
```

Try the wheel for the machine at hand before publishing:

```bash
uvx --from target/dist/duckproof-*-<platform>.whl duckproof check path/to/project
```

Then publish, with a token from PyPI. A version can be published once: a mistake in it takes a new
version to put right.

```bash
uv publish target/dist/*
```

There is no wheel for Windows, or for Linux with musl (Alpine). There, `pip` builds from the source,
which needs a Rust toolchain.
