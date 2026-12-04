---
title: "Inference and checks"
description: "How objects are tracked, type annotations, duck constraints, every check, and tooling."
---

Status as on the [overview](../): `Yes`, `Partial` or `No`.

## How objects are tracked

An instance, list, set or dict is held by reference. What it contains is kept once, in a store
that is part of each path's state and is joined where paths meet. This replaced holding a copy of
the object in every variable, which needed every copy to be found and updated on each change.

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| One object under several names            | Yes     | A change through any name is seen through all of them, including names in a caller, a closure, another object or a half-evaluated expression. |
| A value that may be one of several objects | Partial | It becomes one object that stands for any of its class or kind and holds what either may. Writes through it never replace, they only add. |
| Objects made in a loop                    | Partial | Each pass makes a new one; where passes meet they fold into one that stands for all. |
| Objects reachable only from an unknown value | Partial | Forgotten at the point they stop being named; see row 10 under [Known hazards](../hazards/#found-by-the-second-review). |
| Reclaiming objects nothing refers to      | No      | They stay in the store until the run ends. Not a problem at the size of Django's source. |

## Type annotations

An annotation is taken on trust: Python does not enforce it, so nothing that rests on one is
reported as an error. A mismatch with an annotation is a `type::annotation` warning, and any
other diagnostic worked out from a declared type is a warning too, with a note saying so.
Errors remain what can be proven.

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Parameter and return annotations in `signatures` | Yes | Shown as written, in place of what was inferred. JSON has `annotation` and `returns_annotation` beside the inferred `constraint` and `returns`. |
| An argument that does not fit the parameter's annotation | Yes | A warning, unless the body proves the call fails, which is the error it was before. |
| A body that returns what the function is not declared to | Yes | A warning at the definition.                                  |
| A call that is not followed                | Yes     | Gives what the function is declared to return, marked as declared. A call that is followed gives what the body returns. |
| A function whose body is `...`            | Yes     | With a declared return, it is a declaration: a call is not followed, and gives what is declared. Its arguments are handed to code that is not seen. Without a declared return it is an ordinary function that returns `None`. |
| A constructor that is only declared       | Yes     | Calling the class gives an instance with what the class declares. |
| What is worked out from a declared value   | Yes     | `declared_int + "s"` is a warning, not an error. The mark is carried through expressions and into objects, and `reveal_type` says when a type is declared. |
| An annotated parameter inside its own body | No      | Still collects what the body requires of it, as an unannotated one does, so that what can be proven about a call still is. Its declared type is not used there. |
| `int`, `float`, `str`, `bool`, `None`     | Yes     | `float` accepts an `int`, and `int` a `bool`.                      |
| `list[T]`, `set[T]`, `dict[K, V]`, `tuple[A, B]` and their `typing` names | Yes | `tuple[T, ...]` says nothing. |
| `Optional[T]`, `Union[A, B]`, `A \| B`, `Literal[...]` | Yes |                                                          |
| `Callable[[A], R]`, `Iterable[T]`, `Iterator`, `Sequence`, `Collection` | Partial | That it can be called, or iterated over; not with what. |
| A class of the project                    | Yes     | By name, quoted or not, as the name is bound in the function's module when the call is checked. An instance of an unrelated class does not fit; one of a class with a base outside the project may. |
| `Any`, `object`, a name that is not known | Yes     | Says nothing.                                                      |
| `TypeVar`, generics of the project's own, `Protocol`, `TypedDict`, `Self`, `Type[C]` | No | Say nothing. |
| What a class declares its instances have  | Yes     | `name: T` in the class body and `self.name: T` in a method. A declared instance (from a call that is not followed) has those attributes, as declared; nested a few levels deep. An object the program makes itself has what its constructor gave it, not what is declared. |
| A declared object handed to code that is not followed | Yes | Keeps what it is declared to be: that holds whoever has it. |
| `.pyi` stubs                              | No      | The next step: a file of declarations in place of, or beside, a module. |

## Duck constraints

What the checker infers a parameter must provide, from how the function body uses it.

| Source of the constraint                         | Status  | Notes                                                              |
| ------------------------------------------------ | ------- | ------------------------------------------------------------------ |
| Attribute read (`p.x`)                           | Yes     | Not a `__dunder__` read by name: every object has some of those, so `p.__class__` requires nothing. |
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
| Looked through by `in` (`x in p`)                | Yes     | Requires `__contains__`, or that it be iterable: `None`, a number, a function, or an object of a class with none of `__contains__`, `__iter__` and `__getitem__` cannot be passed. |
| Iterating in `yield from` or `*p`                | No      | Not modelled.                                                |
| Iterating over it (`for x in p`)                 | Yes     | `Iterable[...]`. How the loop body uses the loop variable becomes what each element must provide, through nested loops and calls too. |
| Unpacking it (`a, b = p`, `for k, v in p`)       | Partial | Requires it to be iterable; the unpacked parts are not followed.   |
| Passing it to a builtin that iterates            | Partial | `list`, `tuple`, `set`, `sorted`, `sum`, `min`, `max`, `any`, `all`, `enumerate`, `iter`, `zip`, `map`, `filter`. |
| Subscripting it (`p[0]`, `p["k"]`)               | Yes     | Requires `__getitem__`; assigning to an item requires `__setitem__`, and deleting one (`del p[0]`) `__delitem__`. What the item must provide is not followed. Slices are not modelled. |
| Operators (`p + 1`, `2 * p`, `p < 1`, `-p`)      | Partial | Requires the method that answers (`__add__`, `__rmul__`, `__lt__`, `__neg__`) when the other operand is a number, string, `None` or builtin collection, which cannot answer for the parameter. With two unknown operands either may answer, so nothing is required. `+ - * / %` and the orderings only; `==` is always answered; `p += 1` requires nothing, since `__iadd__` may answer. |
| `len(p)`                                         | Yes     | Requires `__len__`.                                                |
| Attribute write (`p.x = 1`)                      | Yes     | An attribute the body sets is not required, and reading it afterwards is not either. |
| Use through an alias (`q = p; q.x`)              | Yes     | A plain name assigned the parameter, or another such name, stands for it: what is read, called, narrowed, tested or looped over through it is the parameter's (`q = p; if q is None: return` accepts `None`). Once either is assigned something else, or the paths into a join disagree, they are two variables again. Not a name of another function, one code that is not followed may rebind, or one assigned in an unpacking. |
| Reads inside a comprehension                     | Yes     | Constrain the parameter like any other read: `[s.x for s in shapes]` requires `Iterable[Protocol[x]]`. |
| Reads inside a lambda                            | Partial | Constrain the lambda's own parameters. A parameter of the enclosing function read inside a lambda is not constrained by that. |
| Type annotations                                 | Partial | Shown in the signature and checked at calls, as a warning; see [Type annotations](#type-annotations). Not used to say what a parameter is inside its own body. |

## Checks

| Diagnostic                    | Reported when                                                              |
| ----------------------------- | -------------------------------------------------------------------------- |
| `syntax::error`               | The file does not parse, as Python 3 or as Python 2 (the errors are those of whichever parses it better). Then it is not run: what the parser recovered is not the program (Python would run none of it), so nothing else is reported from it but its imports, and what it defines is not known to the files that import it. |
| `type::duck-constraint`       | An argument lacks an attribute the callee requires on every path, does not define the method that answers an operator, subscript or `len` the callee uses it with, cannot be called the way the callee calls it, or cannot be iterated (or its elements do not provide what the callee's loop uses). A number or builtin collection is checked against the operator methods its class defines on Python 2 and 3 alike: a set or frozenset has no items (`first({1, 2})` for `seq[0]`) and of arithmetic only `-`; a tuple or string has no items to change or delete; a list, tuple or string has no `-`, `/`, negation, or `+` with a number on the left; a dict has no arithmetic; and a number is neither subscriptable nor sized. A value only an annotation says is one may be of a subclass that defines the method: that is a warning. |
| `type::not-callable`          | A value that certainly cannot be called is called.                         |
| `type::not-iterable`          | A `for` loop, or a builtin that goes through its argument (`list`, `tuple`, `sorted`), is given a value that certainly cannot be iterated. Nothing after it runs. |
| `type::missing-attribute`     | An attribute is read from an instance whose class certainly lacks it, or from `None`; or from a class of the project, or a module of the project, that neither binds it nor may be given it. A class with a base or metaclass outside the project, or `__slots__`, may have anything. A name assigned as an attribute of anything but `self`, anywhere in the project, may have been given to it. A module's `__getattr__` is followed with the name read, and the read fails only if it raises on every path; while the module is still being imported and has not yet defined it, it is not asked. A class's `__getattr__`, and a descriptor's `__get__`, are followed when they are the project's, and the read gives what they return (see [Attributes answered by the project's own code](../history/the-68/#attributes-answered-by-the-projects-own-code)). |
| `type::may-fail` (warning)    | A call fails inside the function, for the arguments it is given, on some paths but not every one: past a test of unknown outcome, or in a loop; for a test of a `unittest.TestCase` class, likewise. Not for a function defined during the call, a generator expression or `map` that has not been gone through, nor inside a `try` that catches the failure, nor, inside a function, on the branch of a test of what an object gets from its class (`if table.join_type:`) that the value the class holds rules out. |
| `type::failing-call`          | A call fails inside the function for the arguments it is given: following the call reaches an error on every path. Reported at the call, with the line that raises. Also a test of a `unittest.TestCase` class, run as unittest runs it once the module is imported (`setUp`, then the test, on a new object of the class): reported at the test's `def`, or at the class for one it inherits from another file, unless what fails is already reported in the file. |
| `type::arity`                 | Too many positional arguments.                                             |
| `type::missing-argument`      | A parameter without a default gets no argument.                            |
| `type::keyword-argument`      | An unexpected keyword, or two values for one parameter.                    |
| `type::unsupported-operand`   | `str` combined with a number by `+`, `-` or `/`, or two `str` by `-` `*` `/`. |
| `type::division-by-zero`      | Dividing by a number known to be zero.                                     |
| `type::index-out-of-range`    | A known index beyond the end of a tuple.                                   |
| `name::undefined`             | A name is read that nothing binds in any scope it could be looked up in, and that is not a builtin: a binding anywhere in the file counts, before or after, on any path. Not reported in a file that may bind names unseen (`exec` or `eval` without a namespace of their own, unless only Python 2 runs them; `globals()`, `locals()` at module level, `sys.modules[__name__]`, a star import from outside the project), nor inside a `try` that catches `NameError`. A warning in a file that reaches into `sys.modules` otherwise, through which it could be given names, and not at all for a name the project assigns as an attribute of something. |
| `name::unbound`               | A function reads one of its own variables (a parameter, or a name it binds anywhere, not counting comprehension variables and names declared `global` or `nonlocal`) where no path to the read has assigned it: Python raises `UnboundLocalError`. Inside a call being followed, where the arguments decide the way through, it is reported at the call (`type::failing-call` or `type::may-fail`). Not in a file with syntax errors, which may have lost what binds it, nor inside a `try` that catches `NameError`. |
| `name::maybe-unbound` (warning) | A function reads one of its own variables that some paths to the read assigned and one of these did not: one that took another way through an `if` (or `and`, `or`, a conditional expression) at no shallower a depth of conditions than the read, or the first time through a loop the read is in. Not for a path that left a `try` or `with` block part way, by an exception, nor past a loop that did not go round: these are seldom what happens. Not for a read under a condition entered after the paths joined, which is often what makes sure the name was assigned (`if not forced: reply = ask()` then `if forced or reply == "yes"`). Reported once: past a read, the name is assigned. |
| `import::missing-name`        | `from module import name`, where `module` is a module of the standard library whose stub has no such name, as a warning, or a file of the project that binds `name` nowhere, has no submodule of that name, no module-level `__getattr__`, and no star import that may bring it in. Not reported inside a `try` that catches a failed import, nor when any file sets an attribute of that name on anything, nor from a package when a file of the project reaches `sys.meta_path` or `sys.path_hooks` (an import hook may make up the submodule). A warning when the only way the module could get the name is through `sys.modules`, which a file of the project reaches into. |
| `type::missing-attribute` (warning) | An attribute is read from a module of the standard library whose stub has no such name or submodule. A warning: a stub may not list everything a module has at run time. Not on a path only Python 2 takes (a branch whose test is certainly false on Python 3, such as `if six.PY2:` or the `else` of `if PY3:`), nor for a name asked about with `hasattr` or assigned as an attribute anywhere in the project, nor inside a `try` that catches `AttributeError`. |
| `import::missing-module` (warning) | An import of a module of the standard library that the version of Python the code is to run on does not have, by typeshed's `VERSIONS`: removed by then (`cgi` after 3.12), or not added yet (`tomllib` before 3.11). The version is given by `--python-version`, and is the newest typeshed knows of otherwise; on Python 2 nothing is said. Not inside a `try` that catches a failed import, nor in a branch of an `if` whose tests ask the version (or that runs only on Python 2), nor for `distutils`, which setuptools provides. A warning: a package installed beside the code may provide the module (`legacy-cgi`, say). |
| `import::circular`            | Modules of the project import each other, and one reads a name from another that is still running and binds it only further on: `from M import name`, or `M.name` at the top level or in a class body, decorator or default. The order they run in is replayed from the top level of each, taking only imports that certainly run; a name bound anywhere in an `if`, `try` or loop counts as bound. An error when the cycle fails whichever of its modules is imported first. A warning when it fails only from some, and a file nothing in the project imports starts it from one of those. Not for a module that may bind names unseen (`exec`, `globals()`, `sys.modules[__name__]`, a file that does not parse), defines `__getattr__`, or rebinds the name with `global` in a function, nor for dunder names. |
| `type::arity`, `type::annotation`, `type::duck-constraint` from stubs (warnings) | A call of a function or class of the standard library that no signature in its stub takes, or whose every signature declares an argument it certainly does not fit (aliases in the stub followed; `None`, or a value `None` on some path, where the declared type is a class or a protocol `None` lacks a member of); and an argument that breaks a requirement a function's parameter has from such a stub (`take(2, None)` when `take` passes its `seq` to `itertools.islice`). Not inside a `try` that catches the failure, nor on a path only Python 2 takes. |
| `type::unset-attribute` (warning) | A method reads from `self` an attribute that no class the object may be of ever sets: not the class, the classes it inherits from, nor any subclass in the project, in their bodies, their `__slots__`, or through `self` in their methods. Left alone: a class with a base or metaclass outside the project, a decorator, `__getattr__` or `__setattr__`, a method that sets attributes on `self` by a name not written out or through `self.__dict__`, a mixin (named `...Mixin`), or a class an object of which, or of a subclass in the project, finds a method that raises `NotImplementedError` (not one that replaces a method a base writes, which says it is not supported); a name assigned on anything but `self`, or asked about with `hasattr`, anywhere in the project; a read inside a `try` that catches `AttributeError`. A warning because code outside the project may set it. |
| `type::unread-attribute` (warning) | A private attribute (one leading underscore, not a dunder) set through `self` that nothing in the project reads, where a private name within two edits of it, of at least four characters, is read: likely a misspelling. A read is any attribute read or `del`, a name read, `+=` and the like, or the name as a word in any string (`getattr(o, "_x")`, `__slots__`). Left alone: an attribute set in a function that is no method, or in a class with a base outside the project or `__getattribute__`, or one taken to be replaced. A warning because it may be kept only to hold a reference, or read by code outside the project. |
| `type::annotation` (warning)  | An argument, a returned value or an assigned value certainly does not fit what an annotation declares. Python does not enforce annotations, so this is not an error. |
| `type::swapped-arguments` (warning) | Two positional arguments of a call to a function or method of the project are each a name (or `obj.name`) spelled as the parameter the other is passed as: `has_keywords(sigspec, func)` where the function is `has_keywords(func, sigspec)`. A call through `self` in a method, or of a function the module defines further on, is checked once every class and module is known. Not when the two names differ in one word only and those words are opposites (`old` and `new`, `src` and `dst`): passing `new_model, old_model` to `(old_model, new_model)` is often deliberate, nor through the `self` of a method with a decorator (its first parameter may not be the object), nor inside a call being followed. A `classmethod` or `staticmethod` called through `self` is checked. A warning: it is a likely mistake, not a proven one. |
| `reveal::type`                | `reveal_type(expr)` is called (information, not an error).                 |

| Not reported                                        | Notes                                                    |
| --------------------------------------------------- | -------------------------------------------------------- |
| Attribute read on a value that may be `None`        | By choice: paths are often correlated. On a value that is exactly `None` it is an error. |
| A value `None` on one path and not known on another | It is `Unknown`. Keeping the `None` found no bugs and 10 false errors on the yardsticks: see [Values that may be `None`](../history/unbound-none-stubs/#values-that-may-be-none). |
| Possibly unbound names on unlikely paths            | Reached only by an exception part way through a block, or past a loop that did not go round; or read under a later condition. See `name::maybe-unbound`. |
| Unpacking the wrong number of values                |                                                          |
| A builtin whose operator method refuses the operand, or ordering a builtin | A builtin passed where an operator method is required is checked only for whether its class defines the method: `add_one([1])` for `n + 1` is not reported, since a list has `__add__` (which refuses an `int`), nor `small({})` for `n < (1,)`, since a dict orders on Python 2 though not on 3. Attribute reads on builtin values are checked, against typeshed's stubs: `"a".foo` is a `type::missing-attribute` warning. |

## Tooling

| Feature                                       | Status | Notes                                         |
| --------------------------------------------- | ------ | --------------------------------------------- |
| `check` with full, concise and JSON output    | Yes    |                                               |
| `signatures` with text and JSON output        | Yes    |                                               |
| Tests checked against real Python             | Partial | Single-file fixtures only; see [Known hazards](../hazards/). |
| Why a constraint exists (the line that reads) | No     |                                               |
| `.pyi` stub output                            | No     |                                               |
| Suppression comments (`# type: ignore`)       | No     |                                               |
| Python 2 code                                 | Partial | A file that does not parse as Python 3 is parsed as Python 2 (`crates/ruff_python_parser`, Ruff's parser forked with a Python 2 mode), into the Python 3 code that does the same: `print` and `exec` statements, backticks, `raise E, V`, `except E, e:`, tuple parameters, `<>`, `0777`, `10L`, `ur""`, `f(x for x in y,)`, `True` and `False` as names, `async` as a name, tabs; a list comprehension's variable is bound around it, and `__metaclass__` sets the metaclass. A file with `except Error, e:`, the second name written as a variable, is parsed as Python 2 too. A Python 2 file and the other modules of its package directory are Python 2; in them, implicit relative imports are followed and nothing resting on typeshed is said. A Latin-1 file is read by its coding declaration. Not modelled: Python 2's semantics and standard library (see [What to work on next](../#what-to-work-on-next)). No Python 2 interpreter checks the fixtures, which are not run. |
| Baseline (report only new diagnostics)        | No     |                                               |
| Output cap and `explain <code>`               | No     |                                               |
| Configuration file                            | No     |                                               |
| LSP server, MCP server                        | No     |                                               |
| Bounded work                                  | Yes    | Each function definition, call and module-level statement has a budget of statements to infer. When it runs out, that piece of work is abandoned and what it would have told us is `Unknown`. A call from code not itself followed for a call gets 10,000, of which each call inside it costs 100. Calls are followed 32 deep, a function inside itself at most eight times, and not at all when handed just what a run of it that has not returned was. |
| Caching, parallel checking                    | No     |                                               |
