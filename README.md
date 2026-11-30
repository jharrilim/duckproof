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
(`Point.__init__`, `outer.<locals>.inner`), and a default is shown as `=...`. `*args` and
`**kwargs` stand for the variadic parameters whatever they are called.

`--output-format json` prints `{"signatures": [...], "summary": {"files", "functions"}}`. Each
signature has `file`, `line`, `column`, `name`, `signature` (the text form), `params` (each with
`name`, `constraint`, `has_default` and `keyword_only`), `has_varargs`, `has_kwargs` and `returns`;
`constraint` and `returns` are `null` when unknown.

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

## Calls and methods

Arguments are matched to parameters as Python does it: by position, by keyword, with defaults,
keyword-only parameters, `*args` and `**kwargs`. A call that does not fit is reported, and one
that does is checked against the duck constraints and then evaluated. A default is evaluated only
when it is a literal.

A method looked up on an instance is bound to it. What the method does to `self` is carried back
to the variable it was called on:

```python
counter = Counter(start=5)
counter.increment(by=10)
reveal_type(counter.count)   # Literal[15]
```

Decorated functions and classes are `Unknown`, since a decorator may replace them with anything.
Calling a generator function (one with a `yield`) or an `async` function gives `Unknown` rather
than what its body returns; its arguments are still checked.

## Collections

A tuple is tracked element by element (`tuple[Literal[1], Literal["a"]]`), so indexing, unpacking
and `len` are exact and an out-of-range index is an error. Lists, sets and dicts are tracked by
the join of everything put into them, and never by length:

```python
names = []                   # list[Never]
names.append("ann")          # list[Literal["ann"]]
names.append("bob")          # list[str]

shapes = [Point(1, 2), Flat(1)]
for shape in shapes:
    slope(shape)             # error: missing attribute `y` when it is `Flat`
```

Mutation is followed through the name (or `name.attr`) the collection is reached by. A change made
through an alias, or by a function the collection is passed to, is not seen; that can hide element
types but not invent them. Calling a method the checker does not know on a collection resets its
element type to `Unknown`.

## Statements that are not modelled

`try`, `with`, `match`, `import`, `del` and the like still run, so everything such a statement may
rebind, or whose attributes or items it may assign, becomes `Unknown` afterwards.

## Not modelled yet

Closures, generator and coroutine types, imports and modules, inheritance, builtins and typeshed, annotations, comprehensions,
slices, per-key dict types, `*` / `**` unpacking in calls and displays, constraints from operators,
method calls and subscripts, bodies of `try` / `with` / `match`, aliasing of mutable values,
evaluating loops with known bounds (planned as an opt-in CLI flag with a step budget), reporting
errors that only occur for a specific call's arguments, and LSP output.
