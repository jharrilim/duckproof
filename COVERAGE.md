# Coverage

What pycheck models today and what it does not. Use it to pick what to work on next, and update
the row when a feature lands.

**Status:** `Yes` is modelled. `Partial` is modelled with the limits in the notes. `No` is not
modelled.

Anything not modelled is `Unknown`, which is compatible with everything, so a `No` normally means
a missed check rather than a wrong one. Rows marked **Hazard** are the exceptions: places where
the checker can reason from something false; they are collected under Known hazards.

## Yardstick: toolz

Measured on [toolz](https://github.com/pytoolz/toolz) at `451af60`, library code only (tests
excluded). Last measured after iterable constraints.

| Measure                                   | Result    |
| ----------------------------------------- | --------- |
| Diagnostics reported                      | 0         |
| False positives                           | 0         |
| Parameters with an inferred constraint    | 92 of 305 |
| Functions with a known return type        | 26 of 161 |

To re-measure:

```bash
cargo run --release -- check ~/source/repos/toolz/toolz
cargo run --release -- signatures ~/source/repos/toolz/toolz --output-format json
```

## Known hazards

A hazard is a case where the checker gives a confidently wrong type, which can select the wrong
branch or produce a false error. Hazards come before new coverage. When one is found, add it here
with a repro.

None are known at the moment. Every round of probing so far has found some, though, so treat
this as "none found yet" and keep probing, especially on code with classes and shared state.

## What to work on next

Ranked by what would move the toolz numbers, which are low because its parameters are mostly
functions and iterables rather than objects with attributes.

| # | Work                                              | Why                                                        |
| - | ------------------------------------------------- | ---------------------------------------------------------- |
| 1 | Lambdas, comprehensions, generator types          | About 300 lambdas and 37 `yield`s in toolz library code; calls, loops and reads inside them are not seen. |
| 2 | Subscript and operator constraints                | `seq[0]`, `a + b` on parameters.                           |
| 3 | More builtins that take a function or an iterable | `filter` and `key=` allow `None`, so they need a "callable or `None`" requirement; `functools`, `itertools` and `operator` are used throughout toolz. |
| 4 | Imports across modules                            | `toolz.curried` and the tests call functions they import.  |
| 5 | Inheritance                                       | Classes with bases are opaque.                             |
| 6 | Errors for a specific call's arguments            | `describe(Empty(), False)` fails but is not reported.      |
| 7 | Builtins that are known not to change their arguments | Only a short list today; anything else forgets what it is passed. |

## Duck constraints

What the checker infers a parameter must provide, from how the function body uses it.

| Source of the constraint                         | Status  | Notes                                                              |
| ------------------------------------------------ | ------- | ------------------------------------------------------------------ |
| Attribute read (`p.x`)                           | Yes     |                                                                    |
| Read on only some paths                          | Yes     | Optional: `Protocol[x?]`.                                          |
| A path that handles `None`                       | Yes     | `None \| Protocol[x]`. A path that raises does not count.          |
| Read guarded by `hasattr` / `isinstance`         | Yes     | No requirement. "Has `y`, or else has `x`" cannot be expressed.    |
| Passing the parameter to another function        | Partial | Only as a bare name, and only attribute requirements carry over.   |
| Method call (`p.m(1)`)                           | Yes     | Requires `m`, callable with that many arguments and those keywords. |
| Chained read (`p.a.b`)                           | Partial | Requires `a`; nothing about `a.b`.                                 |
| Calling the parameter (`p(1)`)                   | Yes     | `Callable[[int], Unknown]`: the number of arguments and the keywords. Calls that differ in number give `Callable[..., Unknown]`. |
| Call guarded by `callable(p)`                    | Yes     | No requirement.                                                    |
| What the callable must accept or return          | No      | Argument types are shown but not checked against the callable's own constraints; the result's uses are not followed. |
| Passing the parameter to `map` as the function   | Yes     | Callable with one argument per iterable.                           |
| Passing it to `filter`, or as `key=`             | No      | These allow `None`, which cannot be expressed alongside callable yet. |
| Iterating in a comprehension, `yield from`, `in`, or `*p` | No | Not modelled.                                                |
| Iterating over it (`for x in p`)                 | Yes     | `Iterable[...]`. How the loop body uses the loop variable becomes what each element must provide, through nested loops and calls too. |
| Unpacking it (`a, b = p`, `for k, v in p`)       | Partial | Requires it to be iterable; the unpacked parts are not followed.   |
| Passing it to a builtin that iterates            | Partial | `list`, `tuple`, `set`, `sorted`, `sum`, `min`, `max`, `any`, `all`, `enumerate`, `iter`, `zip`, `map`, `filter`. |
| Subscripting it (`p[0]`, `p["k"]`)               | No      |                                                                    |
| Operators (`p + 1`, `p < q`)                     | No      |                                                                    |
| Attribute write (`p.x = 1`)                      | No      |                                                                    |
| Use through an alias (`q = p; q.x`)              | No      |                                                                    |
| Reads inside a lambda or comprehension           | No      |                                                                    |
| Type annotations                                 | No      | Parsed and ignored.                                                |

## Checks

| Diagnostic                    | Reported when                                                              |
| ----------------------------- | -------------------------------------------------------------------------- |
| `syntax::error`               | The file does not parse.                                                   |
| `type::duck-constraint`       | An argument lacks an attribute the callee requires on every path, cannot be called the way the callee calls it, or cannot be iterated (or its elements do not provide what the callee's loop uses). |
| `type::not-callable`          | A value that certainly cannot be called is called.                         |
| `type::not-iterable`          | A `for` loop iterates over a value that certainly cannot be iterated.      |
| `type::missing-attribute`     | An attribute is read from an instance whose class certainly lacks it.      |
| `type::arity`                 | Too many positional arguments.                                             |
| `type::missing-argument`      | A parameter without a default gets no argument.                            |
| `type::keyword-argument`      | An unexpected keyword, or two values for one parameter.                    |
| `type::unsupported-operand`   | `str` combined with a number by `+`, `-` or `/`, or two `str` by `-` `*` `/`. |
| `type::division-by-zero`      | Dividing by a number known to be zero.                                     |
| `type::index-out-of-range`    | A known index beyond the end of a tuple.                                   |
| `reveal::type`                | `reveal_type(expr)` is called (information, not an error).                 |

| Not reported                                        | Notes                                                    |
| --------------------------------------------------- | -------------------------------------------------------- |
| Undefined names                                     | Needs builtins and imports first.                        |
| Attribute read on a value that may be `None`        | By choice: paths are often correlated.                   |
| Possibly unbound names                              |                                                          |
| An error that only occurs for one call's arguments  | Errors found while evaluating a call are suppressed.     |
| Unpacking the wrong number of values                |                                                          |
| Anything about builtin types' attributes or methods | `"a".foo` is `Unknown`.                                  |

## Statements

| Statement                                      | Status  | Notes                                                                 |
| ---------------------------------------------- | ------- | --------------------------------------------------------------------- |
| `x = v`, `o.attr = v`, `o[k] = v`, `a, b = v`  | Yes     | Unpacking into plain names only.                                      |
| `a = b = v`, nested or starred unpacking       | No      | The names become `Unknown`.                                           |
| `x += v` (`+ - * /`)                           | Yes     | On a name or attribute. Treated as `x = x + v`.                       |
| `x //= v` and other operators                  | No      | The name becomes `Unknown`.                                           |
| `x: T = v`                                     | Partial | The annotation is ignored.                                            |
| `def`                                          | Yes     | See Functions.                                                        |
| `class`                                        | Partial | See Classes.                                                          |
| `return`, `raise`, `pass`                      | Yes     |                                                                       |
| `if` / `elif` / `else`                         | Yes     | A condition with a known value selects its branch.                    |
| `while`, `for`                                 | Partial | Inferred to a fixpoint, never executed. A loop's `else` is not modelled. |
| `break`, `continue`                            | Yes     |                                                                       |
| `try`, `with`, `match`                         | No      | Bodies are not checked. Names they bind become `Unknown`, and so does every object they read if they can run code. |
| `import`, `from ... import`                    | No      | Imported names are `Unknown`.                                         |
| `del`, `assert`                                | No      | `assert` does not narrow.                                             |
| `global`, `nonlocal`                           | Yes     | The assignment lands in the scope named.                              |
| `async for`, `async with`                      | No      |                                                                       |

## Expressions

| Expression                                  | Status  | Notes                                                              |
| ------------------------------------------- | ------- | ------------------------------------------------------------------ |
| `int`, `float`, `str`, `bool`, `None`       | Yes     | Integers beyond 64 bits are `Unknown`.                             |
| `bytes`, complex numbers, f-strings         | No      |                                                                    |
| Names                                       | Yes     | An unresolved name is `Unknown`, not an error.                     |
| Attribute read                              | Yes     |                                                                    |
| Call                                        | Partial | Positional and keyword arguments; no `*` / `**` unpacking.         |
| `+ - * /`                                   | Partial | Numbers and strings, folded when known. No operator dunders.       |
| `// % ** @ & \| ^ << >>`                    | No      |                                                                    |
| `not`, unary `-`                            | Yes     |                                                                    |
| Unary `+`, `~`                              | No      |                                                                    |
| `== != < <= > >= is is not`                 | Partial | A single comparison; chains are `Unknown`. Always `bool`.          |
| `in`, `not in`                              | No      |                                                                    |
| `and`, `or`, `x if c else y`                | Yes     |                                                                    |
| List, tuple, set, dict displays             | Partial | No `*` / `**` unpacking inside them.                               |
| Subscript (`o[i]`)                          | Partial | Lists, tuples, dicts, strings. No slices, no `__getitem__`.        |
| `yield`, `yield from`, `await`              | Partial | The operand is checked; the result is `Unknown`.                   |
| Lambda                                      | No      |                                                                    |
| Comprehensions, generator expressions       | No      |                                                                    |
| `x := v`                                    | Yes     | Inside an expression that is not modelled, the name becomes `Unknown`. |

## Functions and calls

| Feature                                        | Status  | Notes                                                                 |
| ---------------------------------------------- | ------- | --------------------------------------------------------------------- |
| Positional, keyword and keyword-only parameters | Yes    | Matched as Python does.                                               |
| `*args`, `**kwargs` parameters                 | Partial | Accept extra arguments; their contents are not typed.                 |
| Defaults                                       | Partial | Evaluated only when a literal; otherwise `Unknown`.                   |
| Evaluating a call with its argument types      | Yes     | Up to 32 calls deep, then the definition's return type.               |
| Recursion                                      | Partial | Cut off by the depth limit.                                           |
| Nested functions and closures                  | Yes     | Names resolve in the enclosing function as it is at the time of the call, or as it was left if it has returned. |
| Inferring a definition                         | Yes     | Done on a copy of the state, without the current values of outer variables: the body runs later. |
| Arguments to code that is not evaluated        | Partial | Every instance passed becomes `Unknown` afterwards and every collection may hold anything, since the code may change them. A short list of builtins (`print`, `len`, `str`, ...) is known not to. |
| Decorated functions                            | No      | `Unknown`. Includes `property`, `staticmethod`, `classmethod`.        |
| Functions held by code that is not evaluated   | Partial | A decorated function, one passed to such code, a method of an object passed to it, or a generator may run at any time. Every outer name its body reaches (directly or through functions it calls) is volatile: what it holds is never known. |
| Functions called by a statement that is not modelled | Partial | May have run by the time the statement ends: what they reach is forgotten once, not permanently. |
| Generator and `async` functions                | Partial | Calls are `Unknown`; arguments are still checked.                     |
| Functions passed as values                     | Yes     | Called when the value is known; a parameter that is called gets a callable constraint. |

## Classes

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Class attributes                          | Partial | Read through an instance. An object held in one (an instance, list, set or dict) is shared and can change through the class, so its contents are `Unknown`. |
| `__init__` and instance attributes        | Yes     | The constructor is evaluated per call.                             |
| Methods                                   | Yes     | Bound to the instance; changes to `self` carry back to the variable. |
| Checking `self` against a method's reads  | No      | By choice: attributes are often set by another method.             |
| Inheritance                               | No      | A class with bases is opaque: any attribute is `Unknown`.          |
| Attributes read through the class (`C.x`) | No      |                                                                    |
| Attributes assigned on the class (`C.x = v`) | Partial | The attribute becomes `Unknown` for every instance.              |
| `obj.__dict__`                            | Partial | Reading it forgets the object, since attributes can be set through it. |
| `__call__`                                | Yes     | Instances of a class that defines it are callable.                 |
| `__iter__`, `__getitem__`                 | Partial | Instances of a class that defines either are iterable; what iterating gives is `Unknown`. |
| Operator dunders (`__add__`, `__eq__`, `__bool__`, `__len__`) and subscripting through `__getitem__` | No | |
| `super()`                                 | No      |                                                                    |
| Decorated classes (`@dataclass`)          | No      | `Unknown`.                                                         |
| Aliased instances (`b = a; b.x = 1`)      | Yes     | Every copy of one object changes together. When it is not known which object is written to, the attribute becomes `Unknown` on each candidate. |
| Attributes every object has (`__dict__`, `__class__`) | Partial | Any `__name__` attribute not defined by the class is `Unknown`. |
| Class body names                          | Yes     | Not visible from methods, as in Python.                            |

## Values and collections

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Literal values as types                   | Yes     | Arithmetic, comparison and string concatenation fold.              |
| Union types                               | Yes     | Two literals of one kind widen: `Literal[1] \| Literal[2]` is `int`. |
| Tuples                                    | Yes     | Per element: indexing, unpacking and `len` are exact.              |
| Lists, sets, dicts                        | Partial | The join of what is put in; no lengths, no per-key dict types.     |
| Removing or replacing elements            | Partial | With one kind of element the type is kept. With several, a kind may be gone, so the element type becomes `Unknown`. `clear()` empties it. |
| Collection methods                        | Partial | The common ones. An unknown method resets the element type.        |
| Mutation through an alias or a callee     | Yes     | Collections carry an identity, as instances do. When it is not known which collection is changed, each candidate's elements become `Unknown`. |
| Executing loops with known bounds         | No      | Planned as an opt-in CLI flag with a step budget.                  |

## Narrowing

| Test                                        | Status  | Notes                                                |
| ------------------------------------------- | ------- | ---------------------------------------------------- |
| `x is None`, `x is not None`, `x == None`   | Yes     |                                                      |
| Truthiness (`if x:`)                        | Partial | Rules out `None` only.                               |
| `not`, `and`, `or`                          | Yes     |                                                      |
| `hasattr(x, "name")`, `callable(x)`          | Yes     | The name must be a string literal.                   |
| `isinstance(x, C)`                          | Partial | One class defined in the file; not a tuple of classes. |
| Early `return` / `raise`                    | Yes     |                                                      |
| Attributes and items (`if self.x is None`)  | No      | Only plain names narrow.                             |
| `type(x) is C`, `x == 1`, `in`              | No      |                                                      |
| `assert`                                    | No      |                                                      |

## Modules and builtins

| Feature                           | Status  | Notes                                                         |
| --------------------------------- | ------- | ------------------------------------------------------------- |
| Checking one file                 | Yes     | Each file is checked on its own.                              |
| Imports between project files     | No      |                                                               |
| Standard library and typeshed     | No      |                                                               |
| Builtin functions                 | Partial | `reveal_type`, `hasattr`, `isinstance`, `callable`, `len`. The rest are `Unknown`. |
| Methods of builtin types          | Partial | List, set, dict and tuple methods only.                       |
| `.pyi` stubs                      | No      |                                                               |

## Tooling

| Feature                                       | Status | Notes                                         |
| --------------------------------------------- | ------ | --------------------------------------------- |
| `check` with full, concise and JSON output    | Yes    |                                               |
| `signatures` with text and JSON output        | Yes    |                                               |
| Why a constraint exists (the line that reads) | No     |                                               |
| `.pyi` stub output                            | No     |                                               |
| Suppression comments (`# type: ignore`)       | No     |                                               |
| Baseline (report only new diagnostics)        | No     |                                               |
| Output cap and `explain <code>`               | No     |                                               |
| Configuration file                            | No     |                                               |
| LSP server, MCP server                        | No     |                                               |
| Caching, parallel checking                    | No     |                                               |
