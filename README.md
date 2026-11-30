# pycheck

A Python type checker built on the ideas explored in
[duckstruct](https://github.com/jharrilim/duckstruct):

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
  compatible with everything, so it only reports what it can prove.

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

## Usage

```bash
cargo run -- check path/to/file_or_dir
```

Diagnostics go to stdout and a one-line summary to stderr. The exit code is 0 when there are no
errors, 1 when there are, and 2 when a file could not be read.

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

In JSON, each diagnostic has `file`, `code`, `severity` (`error`, `warning` or `info`), `message`,
`range`, `related` (other locations, each with `file`, `message` and `range`) and `notes`. Lines
and columns are 1-based, columns count characters, and a range's `end` is exclusive.

### Signatures

`pycheck signatures` prints what was inferred for every function instead of what is wrong: one
line per function or method, in source order.

```bash
cargo run -- signatures path/to/file_or_dir
```

```text
flow.py:17:5: def describe(shape: Protocol[y?, x?], verbose)
flow.py:30:5: def x_or_zero(point: None | Protocol[x])
flow.py:75:5: def pick(flag) -> Point | None
```

This answers "what does this function expect?" for unannotated code without reading its body.
An attribute marked `?` is read on only some paths. A parameter with no known requirement is
printed bare, and an unknown return type is left out. Names are qualified like `__qualname__`
(`Point.__init__`, `outer.<locals>.inner`), a default is shown as `=...`, and a trailing `...`
stands for `*args`, `**kwargs` or keyword-only parameters, which are not modelled yet.

`--output-format json` prints `{"signatures": [...], "summary": {"files", "functions"}}`. Each
signature has `file`, `line`, `column`, `name`, `signature` (the text form), `params` (each with
`name`, `constraint` and `has_default`), `has_extra_params` and `returns`; `constraint` and
`returns` are `null` when unknown.

## Layout

The root package builds the `pycheck` binary; the pipeline lives in `crates/`, front to back:

| Crate         | Role                                                                          |
| ------------- | ----------------------------------------------------------------------------- |
| `diagnostics` | Diagnostic model shared by every phase, plus the full, concise and JSON emitters. |
| `hir`         | Parses with Ruff's parser and lowers to an arena-backed HIR.                  |
| `tycheck`     | `Ty`, scopes, and inference (`infer/` is split by concern: calls, operators). |
| `cli`         | The `pycheck` command line.                                                   |

Unsupported syntax lowers to `Unsupported` HIR nodes, which infer as `Unknown`. Supporting a new
construct means adding a HIR node, its lowering in `crates/hir/src/lower.rs`, and its rule in
`crates/tycheck/src/infer.rs`.

## Testing

```bash
cargo test --workspace
```

End-to-end tests live in `tests/tycheck.rs`. Each fixture in `tests/fixtures/` is checked and its
rendered diagnostics are compared to an [insta](https://insta.rs) snapshot in `tests/snapshots/`;
use `reveal_type(...)` in a fixture to pin an inferred type. Review snapshot changes with
`cargo insta review`, or accept them all with `INSTA_UPDATE=always cargo test`.

## Control flow

Each branch of an `if`, conditional expression, `and` / `or`, or loop is inferred on its own copy
of the path state (`Scope`), and the copies are joined where the paths meet, so a variable bound
differently on two paths gets a union type. A condition whose value is known selects its branch
instead, which is what makes calls precise: `x_or_zero(None)` below is `Literal[0]`.

```python
def x_or_zero(point):       # (point: None | Protocol[x]) -> Unknown
    if point is None:
        return 0
    return point.x

def describe(shape, verbose):  # (shape: Protocol[y?, x?], verbose: Unknown) -> Unknown
    if verbose:
        return shape.y
    return shape.x
```

Loops are inferred as running any number of times, never executed: silent passes join in what
one more iteration produces until the state stops changing, and the reported pass starts from that
state. After 8 passes without settling, whatever is still changing becomes `Unknown`.

## Not modelled yet

Collections, bound methods, keyword arguments and defaults, closures, imports and modules,
inheritance, builtins and typeshed, annotations, `try` / `with` / `match`, constraints from
operators and method calls, evaluating loops with known bounds (planned as an opt-in CLI flag
with a step budget), reporting errors that only occur
for a specific call's arguments, and LSP output.
