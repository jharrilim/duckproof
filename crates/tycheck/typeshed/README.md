# Standard library stubs

The `stdlib/` directory is the standard library part of
[typeshed](https://github.com/python/typeshed), copied unchanged at commit
`1f80171c30fd086986de00bcedb44145e02b9ac9` (2026-12-01): the `.pyi` files and `VERSIONS`,
without typeshed's own tests. It is built into the `pycheck` binary, so checking needs no
setup. Typeshed's license is in `LICENSE`.

To update it, copy `stdlib/` from a newer typeshed commit over this one, and change the
commit above. Then run `scripts/stdlib-names/update.py`, which records what the stubs leave out.
