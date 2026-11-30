# Coverage

What pycheck models today and what it does not. Use it to pick what to work on next, and update
the row when a feature lands.

**Status:** `Yes` is modelled. `Partial` is modelled with the limits in the notes. `No` is not
modelled.

Anything not modelled is `Unknown`, which is compatible with everything, so a `No` normally means
a missed check rather than a wrong one. Rows marked **Hazard** are the exceptions: places where
the checker can reason from something false; they are collected under Known hazards.

## Yardsticks

Two real projects, chosen to be unlike each other. Re-measure both after a feature lands:

```bash
cargo run --release -- check <path>
cargo run --release -- signatures <path> --output-format json
```

### toolz: a functional library

[toolz](https://github.com/pytoolz/toolz) at `451af60`, `toolz/` without its tests. Functions and
iterables, almost no classes or mutable state. Last measured after lambdas and comprehensions.

| Measure                                   | Result    |
| ----------------------------------------- | --------- |
| Diagnostics reported                      | 0         |
| False positives                           | 0         |
| Parameters with an inferred constraint    | 97 of 305 |
| Functions with a known return type        | 33 of 161 |

### Django itself: a stress test

Django 1.10.5's own source, 849 files and about 122,000 lines. It is not something to check for
errors; it shows whether the checker survives a large, dynamic codebase and how long it takes.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Time                                      | 7.4 seconds  |
| Diagnostics reported                      | 0            |

Before the work budget and shared state went in, this crashed, and once the crash was fixed it
took 138 seconds. It was 3.2 seconds before the hazard fixes and comprehensions, which make it
follow more of the code.

Checking the application below together with Django's source takes 3.0 seconds for 893 files.
Of the application's 35 inheriting classes, 2 stop being opaque (the `AppConfig` subclasses, whose
constructor is then checked against Django's). The models have a metaclass, and the serializers
and views inherit from REST framework, which was not included.

### django-realworld-example-app: a framework application

[django-realworld-example-app](https://github.com/gothinkster/django-realworld-example-app) at
`29c9d42`, without its migrations. Django and REST framework: classes that inherit from the
framework, methods the framework calls. Last measured after the hazard fixes.

| Measure                                              | Result    |
| ---------------------------------------------------- | --------- |
| Diagnostics reported                                 | 0         |
| False positives                                      | 0         |
| Parameters with an inferred constraint               | 72 of 142 |
| The same, not counting `self`                        | 30 of 82  |
| Functions with a known return type                   | 11 of 66  |

Signatures are informative here (`request: Protocol[user, data]`,
`instance: Protocol[created_at]`), but `check` has little to check, for reasons that are all in
the tables below. Its 46 imports between project files are followed.

| What the code does                                               | How much        | Why nothing is checked      |
| ---------------------------------------------------------------- | --------------- | --------------------------- |
| Classes inherit from the framework, directly or through a project class | 35 of 42 classes | A class with a base outside the project is opaque. |
| Calls are methods on framework objects (`self.x.filter(...)`)    | 213 of 289 calls | The receiver is `Unknown`.  |
| Names come from Django and REST framework                        | 59 imported names | No stubs.                   |
| Entry points are called by the framework, not by project code    | every view and serializer method | No call site to check arguments at. |

## Known hazards

A hazard is a case where the checker gives a confidently wrong type, which can select the wrong
branch or produce a false error, or where it does not finish. Hazards come before new coverage.
When one is found, add it here with a repro.

Two independent reviews have written adversarial programs and compared the checker's answers with
what Python does. The first found twenty hazards, all fixed, each with a case in
`tests/fixtures/hazards.py` or `tests/fixtures/scripts/`. The second found the sixteen below, which
are open. Each row is one underlying cause.

| # | Hazard | Repro | Checker says | Python does |
| - | ------ | ----- | ------------ | ----------- |
| 1 | A value that holds the same sub-value twice doubles in size | `x = (1,)`, then `x = (x, x)` 24 times; also `x = B(x, x)` and `x = x + x` | takes 48 seconds, and does not finish for 32 | instant |
| 2 | A constructor that is not evaluated gives an instance with no attributes | `Node.__init__` builds a child `Node` recursively; read `.n` four levels down. Also `def __init__(*args)` | false `missing-attribute`; `hasattr` is `Literal[False]` | the attribute is there |
| 3 | An attribute set on a parameter other than by `p.x = ...` is still required | `q = p; q.x = 1; return p.x`; set inside a closure; through `for o in [p]`; through `p.__dict__` | false `duck-constraint` | runs fine |
| 4 | A class changed by code that is not followed keeps its attributes closed | `setattr(I, "y", 1)`; a `classmethod` that does `cls.z = 1` | false `duck-constraint` and `missing-attribute` | runs fine |
| 5 | A list emptied by `*= 0`, `* 0` or `x and []` keeps its element type | `a = [E()]; a *= 0`, then pass it where elements need an attribute | false `duck-constraint` | runs fine |
| 6 | A class passed as a callback is checked against `__init__` despite a metaclass `__call__` | `class C(metaclass=Meta)` with `Meta.__call__(cls, a, b)`; `use(C)` calls `cb(1, 2)` | false `duck-constraint` | runs fine |
| 7 | Between files, closure state and attributes added to a class are not forgotten | `shared.py` has a closure pair and a class; `a.py` calls the setter and does `shared.Box.extra = 1`; `b.py` imports only `shared` | `Literal[True]`; the wrong branch; `hasattr` is `Literal[True]` | `False` |
| 8 | A decorator that is not a plain project function is not applied | `@registry.add`, where `add` appends the function and sets an attribute; `@instance` with `__call__`; `@SomeClass`; `@some_list.append` | `list[Never]`, `Literal[0]` | the function is in the list; the attribute changed |
| 9 | A dunder the language calls implicitly has no effect | `__len__` assigns `self.data = [1]`; then `len(z)` and read `z.data`. Likewise `__bool__`, `__eq__`, `__str__`, `__iter__`, `__getitem__`, `__add__` | `None`, selecting the wrong branch | `[1]` |
| 10 | A write through an alias the checker has lost does not reach the object | `slots = [None]; slots[0] = a; slots[0].v = "s"`; a default argument `def poke(box=h)`; `Holder.ref.v`; `f.me = f; f.me.v`; a project `__getitem__` or property | `Literal[1]` | `"s"` |
| 11 | A loop that needs more than eight passes leaves stale values | twelve names shifted along a chain each iteration, the last holding `"s"` | `Literal[1]`, selecting the wrong branch | `"s"` |
| 12 | An abandoned call does not forget the closure state it reaches | a recursion ten deep that calls a closure's setter at the bottom | `Literal[0]` | `"s"` |
| 13 | `\|=` and `-=` on a set or dict do not reach other names | `st = {1}; same = st; st \|= {"s"}; same` | `set[Literal[1]]` | `{1, "s"}` |
| 14 | `nonlocal` two functions up, after everything has returned | `level3` does `nonlocal a` for a variable of `level1`; a sibling closure reads it | `Literal[1]` | `"three"` |
| 15 | Calling a value that may be one of several functions does nothing | `for fn in [noop, setg]: fn()`; `table.get("k")()`; `f = a if flag else b; f()` | the global is still `Literal[1]` | `"s"` |
| 16 | `global` declared inside a statement that is not modelled | `try: global count; count = "s"` in a function | `Literal[1]` | `"s"` |

Known limits that could still give a wrong answer, with no repro yet:

- A class whose base is outside the project is assumed to be constructed the ordinary way. A
  metaclass on that base could make calling it give something else.
- `exec`, `globals()` and `setattr` on a module can change anything without a trace.
- Calls inside annotations are not evaluated.

## What to work on next

The sixteen open hazards first. The rest is ranked by what the yardsticks need.

| # | Work                                              | Why                                                        |
| - | ------------------------------------------------- | ---------------------------------------------------------- |
| 1 | Stubs for the standard library and frameworks     | Every class in the Django app that inherits does so from Django or REST framework in the end, so all 35 stay opaque; 59 of its imported names come from them too. toolz leans on `functools`, `itertools` and `operator`. |
| 2 | Subscript and operator constraints                | `seq[0]`, `a + b`, `self.context['author']` on parameters. |
| 3 | Generator types                                   | 37 `yield`s in toolz library code; a call to a generator function is `Unknown`. |
| 4 | Bodies of `try` and `with`                        | 11 `try` statements in the Django app; nothing inside them is checked. |
| 5 | A "callable or `None`" requirement                | `filter` and `key=` allow `None`, so nothing is required of a parameter passed to them. |
| 6 | Errors for a specific call's arguments            | `describe(Empty(), False)` fails but is not reported; neither is a key function that fails on the elements it is given. |
| 7 | Signature output polish                           | `Protocol[__class__]` is a requirement every object meets; an empty-list argument shows as `list[Never]`. |
| 8 | Imports inside functions and `try`                | A module first imported there is unknown until the checker reaches it on its own. |
| 9 | `property`, `staticmethod`, `classmethod`         | Decorated, so `Unknown` today; common in class-heavy code. |

## Duck constraints

What the checker infers a parameter must provide, from how the function body uses it.

| Source of the constraint                         | Status  | Notes                                                              |
| ------------------------------------------------ | ------- | ------------------------------------------------------------------ |
| Attribute read (`p.x`)                           | Yes     |                                                                    |
| Read on only some paths                          | Yes     | Optional: `Protocol[x?]`.                                          |
| A path that handles `None`                       | Yes     | `None \| Protocol[x]`. A path that raises does not count.          |
| Read guarded by `hasattr` / `isinstance`         | Yes     | No requirement. "Has `y`, or else has `x`" cannot be expressed.    |
| Passing the parameter to another function        | Partial | Only as a bare name, and only attribute requirements carry over. If the function may set attributes on it, what is read from it afterwards is optional. |
| Method call (`p.m(1)`)                           | Yes     | Requires `m`, callable with that many arguments and those keywords. The method may set attributes, so what is read from `p` afterwards is optional. |
| Chained read (`p.a.b`)                           | Partial | Requires `a`; nothing about `a.b`.                                 |
| Calling the parameter (`p(1)`)                   | Yes     | `Callable[[int], Unknown]`: the number of arguments and the keywords. Calls that differ in number give `Callable[..., Unknown]`. |
| Call guarded by `callable(p)`                    | Yes     | No requirement.                                                    |
| What the callable must accept or return          | No      | Argument types are shown but not checked against the callable's own constraints; the result's uses are not followed. |
| Passing the parameter to `map` as the function   | Yes     | Callable with one argument per iterable.                           |
| Passing it to `filter`, or as `key=`             | No      | These allow `None`, which cannot be expressed alongside callable yet. |
| Iterating in `yield from`, `in`, or `*p`          | No      | Not modelled.                                                |
| Iterating over it (`for x in p`)                 | Yes     | `Iterable[...]`. How the loop body uses the loop variable becomes what each element must provide, through nested loops and calls too. |
| Unpacking it (`a, b = p`, `for k, v in p`)       | Partial | Requires it to be iterable; the unpacked parts are not followed.   |
| Passing it to a builtin that iterates            | Partial | `list`, `tuple`, `set`, `sorted`, `sum`, `min`, `max`, `any`, `all`, `enumerate`, `iter`, `zip`, `map`, `filter`. |
| Subscripting it (`p[0]`, `p["k"]`)               | No      |                                                                    |
| Operators (`p + 1`, `p < q`)                     | No      |                                                                    |
| Attribute write (`p.x = 1`)                      | Yes     | An attribute the body sets is not required, and reading it afterwards is not either. |
| Use through an alias (`q = p; q.x`)              | No      |                                                                    |
| Reads inside a comprehension                     | Yes     | Constrain the parameter like any other read: `[s.x for s in shapes]` requires `Iterable[Protocol[x]]`. |
| Reads inside a lambda                            | Partial | Constrain the lambda's own parameters. A parameter of the enclosing function read inside a lambda is not constrained by that. |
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
| `x += v` (`+ - * /`)                           | Yes     | On a name or attribute. `x = x + v`, except on a list, which is extended in place, and on an instance, which is forgotten since `__iadd__` may do anything. |
| `x //= v` and other operators                  | No      | The name becomes `Unknown`.                                           |
| `x: T = v`                                     | Partial | The annotation is ignored.                                            |
| `def`                                          | Yes     | See Functions.                                                        |
| `class`                                        | Partial | See Classes.                                                          |
| `return`, `raise`, `pass`                      | Yes     |                                                                       |
| `if` / `elif` / `else`                         | Yes     | A condition with a known value selects its branch.                    |
| `while`, `for`                                 | Partial | Inferred to a fixpoint, never executed. A loop's `else` is not modelled. |
| `break`, `continue`                            | Yes     |                                                                       |
| `try`, `with`, `match`                         | No      | Bodies are not checked. Names they bind become `Unknown`, and so does every object they read if they can run code. |
| `import`, `from ... import`                    | Partial | Followed between the files being checked; see Modules and builtins.   |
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
| Lambda                                      | Yes     | A function whose body is one expression: called, checked and closed over like any other. |
| Comprehensions, generator expressions       | Partial | A loop that collects what each iteration produces, with its own variables. A generator expression is inferred where it is written, though it runs as it is consumed. No `async for`, no nested unpacking in the target. |
| `x := v`                                    | Yes     | Inside an expression that is not modelled, the name becomes `Unknown`. |

## Functions and calls

| Feature                                        | Status  | Notes                                                                 |
| ---------------------------------------------- | ------- | --------------------------------------------------------------------- |
| Positional, keyword and keyword-only parameters | Yes    | Matched as Python does.                                               |
| `*args`, `**kwargs` parameters                 | Yes     | Bound in the body: `*args` to a tuple of the extra arguments, `**kwargs` to a dict of them. |
| Defaults                                       | Partial | Evaluated where the function is defined, for what they do. As a value, only a literal default is used; anything else is `Unknown`. |
| Evaluating a call with its argument types      | Yes     | Up to 32 calls deep, then the definition's return type.               |
| Recursion                                      | Partial | Cut off by the depth limit.                                           |
| Nested functions and closures                  | Yes     | Names resolve in the enclosing function as it is at the time of the call. After it has returned, the functions it defined share its variables and keep what they change. |
| Inferring a definition                         | Yes     | Done on a copy of the state, without the current values of outer variables: the body runs later. |
| Arguments to code that is not evaluated        | Partial | Every instance passed becomes `Unknown` afterwards and every collection may hold anything, since the code may change them. A short list of builtins (`print`, `len`, `str`, ...) is known not to. |
| Decorated functions                            | Partial | A decorator defined in the project is called, and what it returns is what the name holds. Any other (`property`, `staticmethod`, a library's) gives `Unknown`. |
| Functions held by code that is not evaluated   | Partial | A decorated function, one passed to such code, a method of an object passed to it, or a generator may run at any time. Every outer name its body reaches (directly or through functions it calls) is volatile: what it holds is never known. |
| Functions called by a statement that is not modelled | Partial | May have run by the time the statement ends: what they reach is forgotten once, not permanently. |
| Generator and `async` functions                | Partial | Calls are `Unknown`; arguments are still checked.                     |
| Functions passed as values                     | Yes     | Called when the value is known; a parameter that is called gets a callable constraint. |

## Classes

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Class attributes                          | Partial | Read through an instance. An object held in one (an instance, list, set or dict) is shared and can change through the class, so its contents are `Unknown`. |
| `__init__` and instance attributes        | Yes     | The constructor is evaluated per call.                             |
| Methods                                   | Yes     | Bound to the instance. What a method does to it reaches every holder through its identity. |
| Checking `self` against a method's reads  | No      | By choice: attributes are often set by another method.             |
| Inheritance from project classes          | Yes     | Attributes, methods and the constructor are found along Python's method resolution order, with several bases too. |
| Inheritance from anything else            | Partial | A base that is not a class of the project (a framework class, a call, a `metaclass=`) makes the class opaque: an attribute it does not define is `Unknown`. |
| `isinstance` with subclasses              | Yes     | Folds both ways unless the class is opaque.                        |
| Attributes read through the class (`C.x`) | Partial | The class's or a base's value; a method is a plain function, so `Base.method(self)` works. A miss is `Unknown`, not an error. |
| Attributes assigned on the class (`C.x = v`) | Partial | The attribute becomes `Unknown` for every instance.              |
| `obj.__dict__`                            | Partial | Reading it forgets the object, since attributes can be set through it. |
| `__call__`                                | Yes     | Instances of a class that defines it are callable.                 |
| `__iter__`, `__getitem__`                 | Partial | Instances of a class that defines either are iterable; what iterating gives is `Unknown`. |
| Operator dunders (`__add__`, `__eq__`, `__bool__`, `__len__`) and subscripting through `__getitem__` | No | |
| `super()`                                 | Yes     | `super()` and `super(Class, self)` in a method, continuing along the order of the object's own class. In a nested function it is `Unknown`. |
| Decorated classes (`@dataclass`)          | Partial | As for functions: a project decorator is called, any other gives `Unknown`. |
| Aliased instances (`b = a; b.x = 1`)      | Yes     | Every copy of one object changes together. When it is not known which object is written to, the attribute becomes `Unknown` on each candidate. |
| Attributes every object has (`__dict__`, `__class__`) | Partial | Any `__name__` attribute not defined by the class is `Unknown`. |
| `__getattr__`, `__getattribute__`         | Yes     | A class that defines or inherits one is opaque.                    |
| `__setattr__`, properties, descriptors    | Partial | Assigning an attribute that may go through one of these forgets the object. |
| `__new__`, a metaclass, `__init_subclass__` | Partial | Calling such a class gives `Unknown`; a class whose base has `__init_subclass__` is opaque. |
| An attribute set on only some paths       | Yes     | May or may not be there: reading it is `Unknown`, and `hasattr` does not fold. |
| `self.__name`                             | Yes     | Private to the class it is written in, as Python mangles it.       |
| `__eq__`                                  | Partial | `==` on an instance whose class defines it is `bool`, not folded.  |
| Objects that refer to themselves          | Partial | `self.parent = self`: the reference back is `Unknown`, since a value cannot contain a copy of itself. |
| Class body names                          | Yes     | Not visible from methods, as in Python.                            |

## Values and collections

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Literal values as types                   | Yes     | Arithmetic, comparison and string concatenation fold.              |
| Union types                               | Yes     | Two literals of one kind widen: `Literal[1] \| Literal[2]` is `int`. |
| Tuples                                    | Yes     | Per element: indexing, unpacking and `len` are exact.              |
| Lists, sets, dicts                        | Partial | The join of what is put in; no lengths, no per-key dict types.     |
| Removing or replacing elements            | Partial | After `pop`, `remove` or `discard` the collection may be empty, so its element type is `Unknown`. Replacing an element keeps the type when there is one kind. `clear()` empties it, and a loop over an empty collection does not run. |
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
| `isinstance(x, C)`                          | Partial | One project class, subclasses included; not a tuple of classes. |
| Early `return` / `raise`                    | Yes     |                                                      |
| Attributes and items (`if self.x is None`)  | No      | Only plain names narrow.                             |
| `type(x) is C`, `x == 1`, `in`              | No      |                                                      |
| `assert`                                    | No      |                                                      |

## Modules and builtins

| Feature                           | Status  | Notes                                                         |
| --------------------------------- | ------- | ------------------------------------------------------------- |
| Imports between the files being checked | Yes | `import a.b`, `from a import b`, relative imports, `import *` and `as`. A module runs the first time it is imported, as in Python. |
| Files that do not import each other | Yes | Checking them together is not running them in sequence: what one file does to a module's state is forgotten before the next file is checked. |
| Module names                      | Partial | From paths: a file's name starts at the nearest ancestor directory without an `__init__.py`. No configuration for other layouts. |
| Calling into another module       | Yes     | The function runs in its own module's scope; errors point back into its file. |
| Module objects (`import a; a.x`)  | Yes     | Attributes are the module's variables and submodules. An attribute it does not have is `Unknown`, not an error. |
| Import cycles                     | Partial | The second module sees what the first has defined so far, as in Python. |
| Imports inside a function, class or `try` | Partial | Use the module if it has already run; otherwise `Unknown`. |
| `__all__`                         | No      | `import *` takes every name not starting with an underscore. |
| Standard library and typeshed     | No      |                                                               |
| Builtin functions                 | Partial | `reveal_type`, `hasattr`, `getattr`, `isinstance`, `callable`, `len`, `type`, `super`, and the ones that hand back their argument's elements: `list`, `set`, `frozenset`, `tuple`, `sorted`, `reversed`, `iter`, `enumerate`, `zip`, `min`, `max`, `next`, `map`, `filter`. `map`, `filter` and `key=` call the function they are given with the elements. The rest are `Unknown`, and forget what they are passed unless known not to change or keep it. |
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
| Bounded work                                  | Yes    | Each function definition, call and module-level statement has a budget of statements to infer. When it runs out, that piece of work is abandoned and what it would have told us is `Unknown`. A function is evaluated inside itself at most three times. |
| Caching, parallel checking                    | No     |                                               |
