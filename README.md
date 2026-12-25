<p align="center"><img src="https://raw.githubusercontent.com/jharrilim/duckproof/main/site/public/favicon.svg" alt="" width="88" height="88"></p>

# duckproof

**Find the Python that will crash.** duckproof is a bug finder. It follows your calls with the values
they pass, annotated or not, and gives a short list of lines that fail
([bugs it found](https://jharrilim.github.io/duckproof/#bugs)).

When a Python function has no annotations, other checkers accept anything passed to it. duckproof
works out what the function needs from its arguments, so it finds what they miss: a `None` that can't be
used, arguments the wrong way round, a callback called wrongly, a crash two calls further in
([each kind, with examples](https://jharrilim.github.io/duckproof/docs/what-it-finds/)).

It is not a type checker, and finding nothing doesn't mean the code is right. Most of the bugs it finds in
released packages, pyright reports too, among far more that aren't bugs: on NLTK, duckproof gives 9
errors and pyright 3,052. It is wrong sometimes as well: about half of its errors were, on packages it had
never seen ([how it was measured](https://jharrilim.github.io/duckproof/docs/contributing/comparison/)).

It is built on the ideas explored in [duckstruct](https://github.com/jharrilim/duckstruct):

- **Duck constraints.** An unannotated parameter is not `Any`. The checker infers what the
  function body needs from it and checks every call against that requirement.
- **Values are types.** The type of `1` is `Literal[1]`, not `int`. Inference doubles as partial
  evaluation: operators fold, and a call re-evaluates the callee with its argument types, so
  results stay as precise as the inputs.
- **Constraints follow control flow.** Only what every completing path reads is required. An
  attribute read on some paths is optional (`Protocol[x, y?]`), a path that handles `None` makes
  `None` acceptable (`None | Protocol[x]`), and `hasattr` / `isinstance` checks guard the reads
  behind them.
- **Unknown is not an error.** Anything the checker does not model yet is `Unknown` and is
  compatible with everything, so it only reports what it can follow.

```python
class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y

class Flat:
    def __init__(self, x):
        self.x = x

def slope(coords):
    return coords.x / coords.y

reveal_type(slope)                # (coords: Protocol[x, y]) -> Unknown
reveal_type(slope(Point(10, 2)))  # Literal[5.0]
slope(Flat(10))                   # error: `Flat` cannot be passed as `coords`: missing attribute `y`
```

## Documentation

The docs are at **[jharrilim.github.io/duckproof/docs](https://jharrilim.github.io/duckproof/docs/)**:
how to install and use it, what errors and warnings claim, the `signatures` command, how
duckproof checks code, area by area, and a reference for the command line, every diagnostic and
the signature format. Their source is in
[`site/src/content/docs/docs/`](https://github.com/jharrilim/duckproof/tree/main/site/src/content/docs/docs/), so a change to what duckproof does
is documented there.

## Install and run

```bash
cargo install --git https://github.com/jharrilim/duckproof duckproof
```

```bash
duckproof check path/to/file_or_dir        # what is wrong
duckproof signatures path/to/file_or_dir   # what every function expects
```

The files given are checked together as one project, so imports between them are followed. The
exit code is 0 when there are no errors, 1 when there are, and 2 when a file could not be read;
warnings do not change it. `--output-format` is `full`, `concise` (one self-contained line per
finding, the default when piped) or `json`, `--python-version` says which Python the code runs
on (`2.7` included), and `--why` makes `reveal_type` say why what it shows is not known. See
[Usage](https://jharrilim.github.io/duckproof/docs/usage/) for the details.

## Development

```bash
cargo test --workspace
```

The binary is built from the root package; the pipeline lives in `crates/`. The docs'
[Layout](https://jharrilim.github.io/duckproof/docs/contributing/layout/) and
[Testing](https://jharrilim.github.io/duckproof/docs/contributing/testing/) pages describe the
crates, the snapshot tests and the check against Python itself.
The docs' [Coverage](https://jharrilim.github.io/duckproof/docs/coverage/) pages list what is
modelled and what is not, feature by feature, along with the known hazards, the measurements on
real projects, and what to work on next.

The site, landing page and docs together, is an [Astro](https://astro.build) project in
[`site/`](https://github.com/jharrilim/duckproof/tree/main/site/):

```bash
npm --prefix site install
npm --prefix site run dev
```

## License

[MIT](https://github.com/jharrilim/duckproof/blob/main/LICENSE). Two parts come from other projects,
under their own licenses: the fork of Ruff's parser
([MIT](https://github.com/jharrilim/duckproof/blob/main/crates/ruff_python_parser/LICENSE)) and
typeshed's stubs for the standard library
([Apache 2.0, parts MIT](https://github.com/jharrilim/duckproof/blob/main/crates/tycheck/typeshed/LICENSE)).
