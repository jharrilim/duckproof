---
title: Diagnostics
description: Every error and warning duckproof reports, what it means, and when it is left out.
---

Each diagnostic is reported by one rule, which has a code, `area::name`, and is of one kind:

- An **error** is proven: Python raises when the code runs that way.
- A **lint** is a likely mistake that cannot be proven. It is printed as a `warning`, unless the
  project [sets it](../settings/) to `"error"` or `"off"`, and its note says what it rests on.

Where an error would be found by way of something that is not proven, it is reported by a lint of
its own instead: `type::arity` is proven, and `type::maybe-arity` is the same problem resting on a
stub or an annotation. So a code alone says which of the two a finding is. See
[Errors and lints](../../errors-and-warnings/) for why the two are kept apart.

Only errors, and lints set to `"error"`, make `duckproof check` exit with 1.

## All codes

| Code | Kind | Reported when |
| ---- | ---- | ------------- |
| [`syntax::error`](#syntaxerror) | error | The file does not parse. |
| [`type::arity`](#typearity) | error | A call passes too many positional arguments. |
| [`type::maybe-arity`](#typearity) | lint | A call likely does not fit the number of arguments the function takes. |
| [`type::missing-argument`](#typemissing-argument) | error | A required parameter gets no argument. |
| [`type::maybe-missing-argument`](#typemissing-argument) | lint | A required parameter likely gets no argument. |
| [`type::keyword-argument`](#typekeyword-argument) | error | A keyword the function does not take, or two values for one parameter. |
| [`type::maybe-keyword-argument`](#typekeyword-argument) | lint | A keyword the function likely does not take, or two values for one parameter. |
| [`type::duck-constraint`](#typeduck-constraint) | error | An argument lacks what the function's body needs from it. |
| [`type::maybe-duck-constraint`](#typeduck-constraint) | lint | An argument likely lacks what the function needs from it. |
| [`type::failing-call`](#typefailing-call) | error | Following a call reaches a failure on every path. |
| [`type::may-fail`](#typemay-fail) | lint | Following a call reaches a failure on some paths, or one that is not proven. |
| [`type::not-callable`](#typenot-callable) | error | A value that cannot be called is called. |
| [`type::maybe-not-callable`](#typenot-callable) | lint | A value that likely cannot be called is called. |
| [`type::swapped-arguments`](#typeswapped-arguments) | lint | Two arguments look swapped. |
| [`type::exhausted-iterator`](#typeexhausted-iterator) | lint | An iterator is given to a function that goes through it more than once: the second time, it gives nothing. |
| [`type::changed-during-iteration`](#typechanged-during-iteration) | error | A dict or set changes size while a loop goes through it: the loop's next step raises RuntimeError. |
| [`type::maybe-changed-during-iteration`](#typechanged-during-iteration) | lint | A dict or set may change size while a loop goes through it. |
| [`type::removed-during-iteration`](#typeremoved-during-iteration) | lint | Items are taken out of a list while a loop goes through it: the loop skips the item after each. |
| [`type::iterated-twice`](#typeiterated-twice) | lint | A parameter declared to take any iterable, an iterator included, is gone through more than once. |
| [`type::not-a-class`](#typenot-a-class) | error | Something that is not a class is used where Python needs one. |
| [`type::maybe-not-a-class`](#typenot-a-class) | lint | Something that is likely not a class is used where Python needs one. |
| [`type::not-an-exception`](#typenot-an-exception) | error | Something that is not an exception is raised, or named by an `except`. |
| [`type::maybe-not-an-exception`](#typenot-an-exception) | lint | Something that is likely not an exception is raised, or named by an `except`. |
| [`type::not-iterable`](#typenot-iterable) | error | A value that cannot be iterated is looped over. |
| [`type::maybe-not-iterable`](#typenot-iterable) | lint | A value that likely cannot be iterated is looped over. |
| [`type::not-sized`](#typenot-sized) | error | `len()` is given a value that has no length. |
| [`type::maybe-not-sized`](#typenot-sized) | lint | `len()` is given a value that likely has no length. |
| [`type::not-subscriptable`](#typenot-subscriptable) | error | A value that cannot be indexed is indexed. |
| [`type::maybe-not-subscriptable`](#typenot-subscriptable) | lint | A value that likely cannot be indexed is indexed. |
| [`type::not-awaitable`](#typenot-awaitable) | error | A value that cannot be awaited is awaited. |
| [`type::maybe-not-awaitable`](#typenot-awaitable) | lint | A value that likely cannot be awaited is awaited. |
| [`type::unawaited-coroutine`](#typeunawaited-coroutine) | lint | A coroutine is made and dropped without being awaited, so its body never runs. |
| [`type::unsupported-operand`](#typeunsupported-operand) | error | An operator is used on values that do not support it. |
| [`type::maybe-unsupported-operand`](#typeunsupported-operand) | lint | An operator is used on values that likely do not support it. |
| [`type::bad-value`](#typebad-value) | error | A value of the right type is one Python refuses there, with ValueError. |
| [`type::maybe-bad-value`](#typebad-value) | lint | A value of the right type is likely one Python refuses there, with ValueError. |
| [`type::division-by-zero`](#typedivision-by-zero) | error | A division by a value known to be zero. |
| [`type::maybe-division-by-zero`](#typedivision-by-zero) | lint | A division by a value that is likely zero. |
| [`type::index-out-of-range`](#typeindex-out-of-range) | error | A known index past the end of a tuple, string or list. |
| [`type::maybe-index-out-of-range`](#typeindex-out-of-range) | lint | An index likely past the end of a tuple, string or list. |
| [`type::missing-key`](#typemissing-key) | error | A dict or set is asked for a key or member it certainly does not hold. |
| [`type::maybe-missing-key`](#typemissing-key) | lint | A dict or set is asked for a key or member it likely does not hold. |
| [`type::bad-format`](#typebad-format) | error | Formatting a string raises: too few or too many values, or one of the wrong kind. |
| [`type::maybe-bad-format`](#typebad-format) | lint | Formatting a string likely raises. |
| [`type::missing-attribute`](#typemissing-attribute) | error | An attribute is read that the object certainly lacks. |
| [`type::maybe-missing-attribute`](#typemissing-attribute) | lint | An attribute is read that the object likely lacks. |
| [`type::unset-attribute`](#typeunset-attribute) | error | An attribute is read that no class of the object ever sets. |
| [`type::maybe-unset-attribute`](#typeunset-attribute) | lint | An attribute is read that no class of the object sets, but some object may have it. |
| [`type::unread-attribute`](#typeunread-attribute) | lint | A private attribute is set but never read, beside one with a close name that is. |
| [`type::annotation`](#typeannotation) | lint | A value certainly does not fit an annotation. |
| [`name::undefined`](#nameundefined) | error | A name is read that nothing binds. |
| [`name::maybe-undefined`](#nameundefined) | lint | A name is read that likely nothing binds. |
| [`name::unbound`](#nameunbound) | error | A local variable is read before anything assigns it. |
| [`name::maybe-unbound`](#namemaybe-unbound) | lint | A local variable may be read before anything assigns it. |
| [`import::missing-name`](#importmissing-name) | error | `from module import name`, where the module has no such name. |
| [`import::maybe-missing-name`](#importmissing-name) | lint | `from module import name`, where the module likely has no such name. |
| [`import::missing-module`](#importmissing-module) | lint | The standard library of the target Python has no such module. |
| [`import::circular`](#importcircular) | error | Modules import each other and one reads a name the other has not bound yet. |
| [`import::maybe-circular`](#importcircular) | lint | The same, where it fails only if one of them is imported first. |
| [`ignore::invalid`](#ignoreinvalid) | lint | An ignore comment does not name a rule, or does not say why, and so ignores nothing. |
| [`ignore::unused`](#ignoreunused) | lint | An ignore comment names a rule that reports nothing on its line. |
| [`reveal::type`](#revealtype) | info | `reveal_type(...)` is called. |

## Why a finding is a lint

A lint's note says which of these it rests on:

| Note says | Why it is not proven |
| --------- | -------------------- |
| this rests on typeshed's stubs, or a stub for a class | A stub may not list everything a module or object has at run time, and Python does not enforce what it declares. |
| this rests on a type annotation | Python does not enforce annotations. |
| this rests on typeshed's list of versions | A package installed beside the code may provide the module. |
| this fails when the generator is gone through | A generator's body does not run until then, which may be never, or not to where it fails. Gone through to the end where it is made (`list(f(x))`), it is an error. |
| this fails only if it holds an element | How many elements a list, set or dict holds is not tracked. |
| the class is made by a metaclass, or was handed to code that is not followed | Something may have put another method in its place. |
| the project reaches into `sys.modules` | A module can be given names there that are not written as bindings. |
| whether that path is taken is not known | The call fails on some paths, but not on every one. |
| a likely mistake, or likely a misspelling | Nothing goes wrong that can be shown. |

## Syntax

### syntax::error

**Error.** The file does not parse, as Python 3 or as Python 2; the errors are those of whichever
parses it better. Such a file is not run, since Python would run none of it, so nothing else is
reported from it but its imports, and what it defines is not known to the files that import it.

```text
broken.py:1:12: error[syntax::error]: Expected a parameter or the end of the parameter list
```

## Calls

### type::arity

**Error, or lint.** A call passes more positional arguments than the function takes.

```python
def add(a, b):
    return a + b

add(1, 2, 3)   # error[type::arity]: `add` takes 2 positional argument(s) but 3 were given
```

Calls of builtin functions and of the methods of builtin values are errors too (`[].append(1, 2)`).
It is `type::maybe-arity` when it rests on the stub of another module (`json.loads()` gives "`json.loads` cannot be
called this way: it is missing `s`"), or when the call is through `self` in a class made by a
metaclass, or handed to code that is not followed, either of which may replace the method.

### type::missing-argument

**Error, or lint.** A parameter without a default gets no argument.

```python
add(1)         # error[type::missing-argument]: `add` is missing required argument(s): `b`
```

It is `type::maybe-missing-argument` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::keyword-argument

**Error, or lint.** A call passes a keyword the function does not take, or two values for one parameter.

```python
add(1, 2, c=3) # error[type::keyword-argument]: `add` got an unexpected keyword argument `c`
```

It is `type::maybe-keyword-argument` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::duck-constraint

**Error, or lint.** An argument does not provide what the function's body needs from it: an
attribute read on every path, the method that answers an operator, a subscript or `len`, being
callable the way it is called, or being iterable (with elements that provide what the loop uses).
The related locations lead to where the body needs it: each function the argument is passed on to, then
the line that uses it. Where it is used on some paths only, up to three such lines are shown.

```python
def slope(coords):
    return coords.x / coords.y

slope(Flat(10))  # error[type::duck-constraint]: `Flat` cannot be passed as `coords`: missing attribute `y`
                 #   `coords.y` is read here
```

It is `type::maybe-duck-constraint` when it rests on a stub (a builtin value or an object of the standard library, whose
stub may not list every attribute), when the function is a generator (whose body runs only when
it is gone through), when only the elements of a collection would fail (which may hold none), or when
the value may be one of several things and some of them would do (`None` on one path, a list on another).
Also given for a function of the standard library that a parameter is handed on to:
`take(2, None)` when `take` passes its `seq` to `itertools.islice`.

`None` given to a function of the standard library that always raises `TypeError` for it is an error too:

```python
int(None)              # error[type::duck-constraint]: `None` cannot be passed to `int`: it raises `TypeError`
re.match("a", None)    # error, and so are os.path.join("a", None), time.sleep(None), "a".startswith(None)
```

That goes by a list of some 220 such calls (`refuses_none.txt`), each of which the tests have Python run,
and not by the stub, which would be no proof: Python does not enforce annotations. For other functions it is
`type::annotation`, a lint. So it is where the project puts something else under the name
(`patch("time.sleep")`, `time.sleep = f`), and `type::maybe-duck-constraint` for a method of an object that only
a stub gives the type of (`re.compile("a").match(None)`).

A number, string or builtin collection is checked against the operator methods its class
defines, which are the same on Python 2 and 3, so what it lacks is an error:

```python
def first(seq):
    return seq[0]

first({1, 2})  # error[type::duck-constraint]: `set[int]` cannot be passed as `seq`: it does not define `__getitem__`
               #   `seq` needs `__getitem__` here
```

A value that only an annotation says is a collection may be of a subclass that defines the
method, so for one of those it is the lint. Ordering (`p < 1`) is not checked for builtins: a dict
can be ordered on Python 2. Nor is a method that is there but refuses the other operand: a list
has `__add__`, so `add_one([1])` for `n + 1` is not reported.

### type::failing-call

**Error.** The call is followed with the arguments it is given, and the function fails for them
on every path. The related locations are the calls on the way (the five places nearest to the failure, if
there are more), then the line that raises. The note gives the code of what fails there.

```python
def describe(item, verbose):
    if verbose:
        return item.name   # raised here
    return "item"

describe(None, True)       # error[type::failing-call]: this call fails: `None` has no attribute `name`
```

Unlike the other codes for calls, it also claims the call is reached. A test of a
`unittest.TestCase` class is run as unittest runs it (`setUp`, then the test, on a new object),
and a test that fails is reported at its `def`.

### type::may-fail

**Lint.** Following the call reaches a failure on some paths but not on every one: past a
test whose outcome is not known, or in a loop.

```python
describe(None, flag)       # warning[type::may-fail]: this call may fail: `None` has no attribute `name`
```

Not for a function defined during the call, a generator or `map` not yet gone through, nor
inside a `try` that catches the failure. Nor, inside a function, on the branch of a test of what
an object gets from its class that the class's value rules out (`if table.join_type:` where the
class sets `join_type = None`): the value is forgotten there, since the function may run after
something changes the class, but only such a change opens the branch.

### type::not-callable

**Error, or lint.** A value that certainly cannot be called is called.

```python
answer = 42
answer()       # error[type::not-callable]: `Literal[42]` is not callable
```

It is `type::maybe-not-callable` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::swapped-arguments

**Lint.** Two positional arguments of a call to a function or method of the project are each
a name, or an attribute such as `self.sigspec`, spelled as the parameter the other is passed as.

```python
def has_keywords(func, sigspec=None): ...

def wrap(func, sigspec):
    has_keywords(sigspec, func)  # warning[type::swapped-arguments]: the arguments to `has_keywords` look swapped
```

Only when both arguments are names or attributes. Not for a pair that names two ends of one
relation and differs only there (`old_model` and `new_model`, `source` and `target`, `left` and
`right`, `a` and `b`), which is often passed either way on purpose; nor through the `self` of a
method with a decorator, unless what that gives back is seen to call the method with the object.

### type::exhausted-iterator

**Lint.** An iterator is passed to a function of the project that goes through that parameter
more than once on some path. An iterator gives each item once (data model, "Iterator Types"):
the second time, a loop over it does not run and `list` of it is empty.

```python
def report(rows):
    total = sum(rows)
    for row in rows:      # nothing left: the loop does not run
        print(row, total)

report(r * 2 for r in data)   # warning[type::exhausted-iterator]
report([r * 2 for r in data]) # fine
```

An iterator is what a generator function or a generator expression gives, or `map`, `filter`,
`zip`, `enumerate`, `reversed` or `iter`, or what is declared `Iterator` or `Generator`. On Python 2, `map`, `filter` and `zip` give lists, which are not. A pass
counts when it goes through to the end: a loop that cannot stop early, unpacking, `list`,
`tuple`, `set`, `sorted`, `sum`, `min`, `max`, or a method of a builtin value that takes every item
(`join`, `extend`, `update`). A loop that may stop early (`break`, `return`) takes items and
leaves the rest, as reading a file's header and then the rest of it does, so it is not one; nor
are passes on two paths that cannot both be taken. Followed through calls: a function that hands
the parameter to one that goes through it again does so too. A lint because nothing is raised:
the second pass sees nothing.

### type::iterated-twice

**Lint.** A parameter is declared `Iterable`, `Iterator` or `Generator`, so an iterator may be
passed for it, and the body goes through it more than once, as
[`type::exhausted-iterator`](#typeexhausted-iterator) counts it.

```python
def write_all(chunks: Iterable[bytes]) -> bytes:
    size = sum(len(c) for c in chunks)
    return b"".join(chunks)   # warning[type::iterated-twice] at `chunks`
```

Declare `Sequence` or `Collection` instead if it is gone through more than once, or take a list of
it first (`chunks = list(chunks)`).

### type::changed-during-iteration

**Error.** A dict or set changes size while a `for` loop goes through it, on a path that goes on
to the loop's next step: that step raises `RuntimeError` ("dictionary changed size during
iteration"). Found by following what the program does, so a change made by a function the loop
calls counts, and so does a dict reached under another name.

```python
def drop_private(settings):
    for key in settings:
        if key.startswith("_"):
            del settings[key]   # error[type::changed-during-iteration]

drop_private({"_token": "x", "name": "y"})
```

Left alone: a loop that stops right after (`break`, `return`), and putting a new value under a key
the dict already holds (`settings[key] = ...` with the loop's own key), which changes no size. Go
through a copy (`for key in list(settings):`) to change the dict as you go.

`type::maybe-changed-during-iteration` (a lint) is where the size may change: a key put in that
may be new, `set.add`, `update`, or a change behind a test whose outcome is not known. Something put
in and something taken out may leave the size as it was, which Python does not always notice, so
that is this lint too.

### type::removed-during-iteration

**Lint.** An item is taken out of a list (`remove`, `pop`, `del`, `clear`, or `insert`, which
moves the rest) while a `for` loop goes through it. Python raises nothing, but the loop goes by
position, so it skips the item that moves into the place of the one taken out.

```python
for item in items:
    if item < 0:
        items.remove(item)   # warning[type::removed-during-iteration]: two negatives in a row keep one
```

Appending is left alone: a loop over a work list that grows as it goes is a common idiom.

## Values and operators

### type::not-a-class

**Error, or lint.** `isinstance()` and `issubclass()` ask about a class, or a tuple of them, and a
class statement inherits from classes (3.3.3). Given a string, a list, a function, a module or an
ordinary object instead, Python raises `TypeError`.

```python
import threading

isinstance(1, "int")            # error[type::not-a-class]: `Literal["int"]` is not a class: `isinstance()` raises `TypeError`

class Worker(threading): ...    # error[type::not-a-class]: `module[threading]` is not a class: a class cannot inherit from it
```

A tuple is looked at as far as Python does: until one of its classes matches. Not reported: an object
that answers for itself (`__instancecheck__`, `__bases__`, `__mro_entries__`), and any base beside a
`metaclass=`, which may take what it likes.

It is `type::maybe-not-a-class` when it rests on something not proven, such as a value whose type comes from an annotation.

### type::not-an-exception

**Error, or lint.** What is raised (7.8) and what an `except` names (8.4) has to be built on
`BaseException`. Raising anything else raises `TypeError` in its place, and so does an `except` that
names anything else, once it is asked about something raised.

```python
def area(shape):
    raise NotImplemented   # error[type::not-an-exception]: `NotImplemented` is not an exception: raising it raises `TypeError`
```

`NotImplemented` is what an operator's method returns for the other side to be asked; the exception
is `NotImplementedError`. Not looked at: the cause in `raise ... from cause`, and code for Python 2.

It is `type::maybe-not-an-exception` when it rests on something not proven, such as a value whose type comes from an annotation.

### type::not-iterable

**Error, or lint.** A `for` loop, unpacking (`a, b = value`), a builtin that goes through its argument
(`list`, `sorted`, `sum`, `any`), a method of a list or set that does (`extend`, `union`), or a function
of the standard library that asks for an iterator as it is called, as every CPython from 3.8 on does
(`itertools.islice`, `functools.reduce`, `collections.deque`, `str.join`), is given a value that certainly
cannot be iterated. Nothing after it runs. Not `itertools.chain`, say, which asks only when it is gone
through itself.

```python
for ch in 7:   # error[type::not-iterable]: `Literal[7]` is not iterable
    ...
```

It is `type::maybe-not-iterable` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::not-sized

**Error, or lint.** `len(x)` asks the type of `x` for `__len__` (data model 3.3.7): a number,
`bool`, `None`, a function, an iterator (a generator, or what `map`, `filter` and `zip` give on
Python 3) and an object of a class of the project without `__len__` have none, and `len()` raises
`TypeError`.

```python
squares = (n * n for n in range(5))
len(squares)   # error[type::not-sized]: `Iterator[int]` has no length: `len()` raises `TypeError`
```

It is `type::maybe-not-sized` when it rests on something not proven, such as a value whose type comes from an annotation.

### type::not-subscriptable

**Error, or lint.** `x[k]` asks the type of `x` for `__getitem__` (data model 3.3.7): a number,
`bool`, `None`, a set, a function, an iterator and an object of a class of the project without
`__getitem__` have none, and the subscript raises `TypeError`. A class is not asked: `list[int]`
goes through `__class_getitem__`.

Assigning an item or a slice (`x[k] = v`) asks for `__setitem__`, and deleting one for `__delitem__`:
a tuple, a string, a `range` and a set have neither.

```python
ports = map(int, "80-443".split("-"))
first = ports[0]   # error[type::not-subscriptable]: `Iterator[int]` is not subscriptable
```

It is `type::maybe-not-subscriptable` when it rests on something not proven.

### type::not-awaitable

**Error, or lint.** `await` is given a value that certainly cannot be awaited: a value of a builtin
type, a function that was not called, an asynchronous generator, or an object of a class with no
`__await__`. Often the function called is not `async`.

```python
def load():
    return 1

async def main():
    await load()   # error[type::not-awaitable]: `Literal[1]` cannot be awaited
```

It is `type::maybe-not-awaitable` when it rests on something not proven, such as what an annotation
or a typeshed stub says.

### type::unawaited-coroutine

**Lint.** A statement only calls a coroutine function (`async def`), and nothing keeps the coroutine
that makes. None of the body runs until the coroutine is awaited, so it never does.

```python
async def save(row):
    ...

async def main():
    save(1)         # warning[type::unawaited-coroutine]
    await save(1)   # fine
```

A lint because Python raises nothing: it warns, when the coroutine is destroyed, that it "was never
awaited". Left alone where what is called is not known (a method of a
parameter, a decorated function or an abstract method, say), where one of
the functions it may be is not a coroutine function, and where the coroutine is kept or handed on:
`task = save(1)` is not reported, even if `task` is never awaited.

### type::unsupported-operand

**Error, or lint.** An operator is used on values that certainly do not support it, such as a
string and a number with `+`, `-` or `/`, two strings with `-`, `*` or `/`, or `in` on something
that is not a container.

```python
"total: " + 1  # error[type::unsupported-operand]: unsupported operand types for `+`: `Literal["total: "]` and `Literal[1]`
```

It is `type::maybe-unsupported-operand` when a value's type comes from an annotation.

### type::bad-value

**Error, or lint.** A value of the right type is one Python refuses there, and `ValueError` is raised:
a slice with a step of zero, or a list's slice with a step (`l[::2] = values`) assigned more or fewer
values than it picks; or unpacking a value that gives another number of items than there are targets,
or with a starred target, fewer than the others. So does looking for what a sequence does not hold
(`names.index("c")`, `names.remove("c")`), and `max` or `min` of nothing; and giving a builtin
function what it will not take: `int("1.5")`, `range(0, 5, 0)`, `text.split("")`, `open(path, "rw")`,
`"%y" % 1`.

```python
width, height = (3, 4, 5)   # error[type::bad-value]: too many values to unpack (expected 2, got 3)
row = [1, 2, 3, 4]
row[::2] = ["a"]   # error[type::bad-value]: 1 item(s) are assigned to a slice of 2, which takes as many as it picks where it has a step
```

It is `type::maybe-bad-value` when it rests on something not proven.

### type::division-by-zero

**Error, or lint.** A division by a value known to be zero. A zero written out (`1 / 0`) is left alone,
since that is almost always on purpose.

```python
size = 0
ratio = 10 / size  # error[type::division-by-zero]: division by zero
```

It is `type::maybe-division-by-zero` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::index-out-of-range

**Error, or lint.** A known index past the end of a tuple, a string written out, or a list whose items are followed one by one (not one made in a loop or taken on trust, which may have grown): read, assigned, deleted or given to `pop`. Also `pop` from an empty list.

```python
pair = (1, "a")
pair[2]        # error[type::index-out-of-range]: index 2 is out of range for `tuple[Literal[1], Literal["a"]]`
```

It is `type::maybe-index-out-of-range` when it rests on something not proven, such as a value whose type comes from an annotation, or a method something may have replaced.

### type::missing-key

**Error, or lint.** A key is read that the dict certainly does not hold: what it holds is known
key by key, and nothing not followed has had it since. So is one deleted or given to `pop` without a
default, a member a set does not hold given to `remove`, and `pop` or `popitem` from an empty one.

```python
sizes = {"small": 1}
sizes["large"]  # error[type::missing-key]: `Literal["large"]` is not a key of `dict[Literal["small"], Literal[1]]`
```

It is `type::maybe-missing-key` when it rests on something not proven, such as a value whose type
comes from an annotation. A key that a function called looks up on some paths only is not
reported. Not inside a `try` that catches `KeyError`.

### type::bad-format

**Error, or lint.** Formatting a string certainly raises, every piece being known: too few or too
many values for `%`, `%d` of a string, a spec `None` does not take, or an item of a `join` that is
not a string.

```python
"%s of %s" % ("a",)  # error[type::bad-format]: not enough arguments for format string
```

It is `type::maybe-bad-format` when it rests on something not proven, such as a value whose type
comes from an annotation.

## Attributes

### type::missing-attribute

**Error, or lint.** An attribute is read from an instance whose class certainly lacks it, from
`None`, from a class or module of the project that neither binds it nor may be given it, or from a
module, class or object of the standard library that has it in no version of CPython.

```python
Point(1, 2).z  # error[type::missing-attribute]: `Point` has no attribute `z`
json.dumsp     # error[type::missing-attribute]: module `json` has no attribute `dumsp`
```

Or a method sets on `self` a name that `__slots__` leaves no room for: the class, every class it
inherits from and every subclass in the project have one, and none lists the name.

```python
class Key:
    __slots__ = ("key",)

    def __init__(self, key):
        self.kye = key  # error[type::missing-attribute]: `Key` has no attribute `kye`
```

Or an attribute that is a property is assigned and has no setter, or deleted and has no deleter:
Python hands the assignment to the property, which raises `AttributeError`. A method that assigns one
on `self` is reported whether or not anything calls it, where every class that inherits the method
has such a property there, unless the method tests the property first (`if self.key is None:`): what it
gives decides whether the assignment is ever reached.

```python
class Row:
    @property
    def key(self):
        return self.id

    def rekey(self, value):
        self.key = value  # error[type::missing-attribute]: property `key` of `Row` has no setter
```

Left alone when read: a class with a base or metaclass outside the project, or `__slots__`; a name assigned
as an attribute of anything but `self` anywhere in the project; a name asked about with `hasattr`;
a read inside a `try` that catches `AttributeError`. A module's `__getattr__`, a class's
`__getattr__` and a descriptor's `__get__` are followed when they are the project's, and the read
fails only if they raise on every path.

It is `type::maybe-missing-attribute` for a name of the standard library that some version of CPython
has or had, though typeshed's stub does not list it, and for a value whose type comes from an
annotation or a stub:

```python
time.clock     # warning[type::maybe-missing-attribute]: module `time` has no attribute `clock`
```

Two such values are known better, where nothing at all has the name: no version of CPython, no stub
of the standard library, and nothing in the project but reads of it. Then it is an error:

- on the path where `isinstance(value, bytes)` is true, for a builtin class or one of the standard
  library: the test is a fact, whatever else is known of the value;
- for what the standard library returns (`inspect.signature(f).parameters`), in a project that
  annotates nothing, or nothing but numbers and strings (the value then has to be of a class that is
  not a builtin). With other annotations it may be one that a wrong annotation describes, and it is a
  warning.

```python
def text(value):
    if isinstance(value, bytes):
        return value.decodee()  # error[type::missing-attribute]: `builtins.bytes` has no attribute `decodee`
```

### type::unset-attribute

**Error, or lint.** A method reads from `self` an attribute that no class the object may be of ever
sets: not the class, the classes it inherits from, nor any subclass in the project, in their
bodies or through `self` in their methods. One that `__slots__` lists still has to be set. A method
that reads the name before it sets it (`if self.rows is None: self.rows = []`, `self.count += 1`) does
not count as setting it: on an object without one, the read raises first. A read through `getattr(self, name)`
with no default counts too, where the checker knows the names it may be (`f"handle_{kind}"` in a
loop over known kinds).

```python
class Report:
    def render(self):
        return self.titel  # error[type::unset-attribute]: `Report` and its subclasses never set `titel`
```

The same goes for an object other than `self`, in the function that finds out what it is:
`isinstance` found it to be of the class, or the function made it and handed it to code that is not
followed, which leaves only its class known.

```python
def merge(report, other):
    if isinstance(other, Report):
        return other.boddy  # error[type::unset-attribute]: `Report` and its subclasses never set `boddy`
```

Nor does it matter that a class method makes the object: after `obj = cls(...)`, with `obj` bound only
there, `obj.x` is read from an object of the class it is called on.

Not where only the caller knows what the object is: the read may be on a path meant for others
(`if node.kind == "index": node.entries`). Nor for an object only annotated to be of the class.

Left alone: a class with a base outside the project, unless that is a class of the standard library,
which gives what it is known to have and no more; one with a metaclass, a decorator, `__getattr__` or
`__setattr__`; a method that sets attributes by a name not written out, or through
`self.__dict__`; a mixin (named `...Mixin`); a class one of whose methods raises
`NotImplementedError`, unless the project itself makes objects of that class by calling it
(`Load(field)`), which is then in use as it is. But where the project has a class that is none of these and gets the method from
such a one, the method runs on its objects, and what they lack is reported. A class that writes
some of the methods its base left raising `NotImplementedError`, and never calls the others on `self`, is
finished: it does not support those. A method
with a decorator is judged where what the decorator gives back is seen to call it with the object: a
property, or a class of the project built on `property` that hands its getter the object; a function
that calls the method with its own first argument, outside any `try` or `with` that would catch the
error; the method itself; or one of `functools`, `contextlib`, `abc` and `typing` that does. Also left
alone: a name assigned on anything but `self`, or asked of `self` with `hasattr`;
a read inside a `try` that catches `AttributeError`, or a `with` given it
(`contextlib.suppress(AttributeError)`).

Whether anything calls the method does not matter: calling it raises. Nor does it matter that
code outside the project might set the attribute, or that the project sets it later: a call made
before that is a `type::failing-call`. It is `type::maybe-unset-attribute` where the program
itself gives a reason to doubt it, which the note names:

- the method was followed on an object that has the attribute, or whose class is not known;
- the project itself sets attributes on such an object under names worked out as it runs
  (`setattr(obj, name, value)`, `vars(obj).update(values)`, `exec`), or hands it to a function of
  its own that could not be followed. An object that was only handed to a library is still an error:
  nothing says the library sets the attribute;
- a string in the project is the name, or reaches it through a dot (`"report.title"`), by which an
  object can be given it (a key, an option of `argparse`, `mock.patch`, `exec`). One that only
  mentions it, as a docstring may, does not count, nor does a key looked up or deleted
  (`options.pop("title", None)`, `del options["title"]`), which gives nothing its name. Where `__slots__` leaves
  the objects no room for the attribute, only a string that reaches it through a dot counts;
- the project asks `hasattr` whether some other object has it;
- a class that does not inherit from this one holds the method too;
- another class of the family may give its objects any name (a `__getattr__`), and only some of them
  cannot have this one;
- the project assigns `__class__`, or makes classes by calling `type(name, bases, namespace)` from
  this class or from bases not written out, and another of its classes sets the attribute;
- the name read is worked out, not written out (`getattr(self, name)`).

### type::unread-attribute

**Lint.** A private attribute (one leading underscore) is set through `self` and nothing in
the project reads it, while a private name within two edits of it is read: likely a misspelling,
so what reads the intended attribute sees an older value or none.

```python
class Report:
    def __init__(self):
        self._cache = {}

    def render(self):
        self._cahce = None   # warning[type::unread-attribute]: nothing in the project reads `_cahce`, but `_cache` is read
        return self._cache
```

A read is any attribute read, `del`, augmented assignment, or the name as a word in any string
(`getattr(o, "_x")`, `__slots__`). Left alone in a class with a base outside the project or
`__getattribute__`. A lint because the attribute may be kept only to hold a reference, or read
by code outside the project.

## Annotations

### type::annotation

**Lint.** An argument, a returned value or an assigned value certainly does not fit what an
annotation declares. Python does not enforce annotations, so this is never an error. Not reported inside
a `try` with `except TypeError`, or a `with` that expects a failure (`pytest.raises(...)`), where the value is
wrong on purpose.

```python
def double(n: int) -> int:
    return n * 2

double("ab")   # warning[type::annotation]: `Literal["ab"]` is passed as `n`, which is declared `int`
```

The same goes for a function of the standard library, whose stub declares its parameters. See
[Type annotations](../../checks/annotations/).

## Names

### name::undefined

**Error, or lint.** A name is read that nothing binds in any scope it could be looked up in,
and that is not a builtin. A binding anywhere it could come from counts, earlier or later in the
file and on any path.

```python
def area(shape):
    return sahpe.radius  # error[name::undefined]: `sahpe` is not defined
```

Not reported in a file that may bind names unseen: one that uses `exec` or `eval` without a
namespace of their own, `globals()`, `locals()` at module level, `sys.modules[__name__]`, or a
star import from outside the project. Only reading `globals()` (`globals()[name]`, `name in globals()`,
`globals().get(name)`) does not count. Not reported in any file of a project where one adds builtins
under names that cannot be worked out. Where a function adds what it is given
(`def add(**names)`, with a loop calling `setattr(builtins, name, value)`), the names are those its
calls write out. Nor inside a `try` that catches `NameError`, nor for a name
the project assigns as an attribute of something. Builtins of Python 2 (`unicode`, `xrange`) are
taken to be there, for code written for both. It is `name::maybe-undefined` in a file that reaches into `sys.modules`
otherwise, through which a module can be given names. Nor in a branch no run gets
to, because its test is known (`mode = "a"`, then `if mode == "b":`, or the right of `False and ...`); one under `__name__ == "__main__"`
still counts.

Something outside the project may provide a name, as IPython provides `get_ipython`. Once a read of
one has succeeded in a `try` that catches `NameError`, or `hasattr(builtins, "name")` was true, the
name is there for what comes after on that path, and nothing is reported. Anywhere else in the
project, a name some file is ready for not to be there (`except NameError`, or that question) is
`name::maybe-undefined`. `except Exception` does not say that of a name.

```python
def in_notebook():
    try:
        get_ipython
    except NameError:
        return False
    return get_ipython() is not None  # fine: it is there

def shell():
    return get_ipython()  # warning[name::maybe-undefined]: `get_ipython` is not defined
```

### name::unbound

**Error.** A function reads one of its own variables where no path to the read has assigned it,
so Python raises `UnboundLocalError`.

```python
def report():
    print(count)   # error[name::unbound]: `count` is read before anything assigns it
    count = 1
```

Inside a call being followed, where the arguments decide the way through, it is reported at the
call instead, as [`type::failing-call`](#typefailing-call) or [`type::may-fail`](#typemay-fail).
Not in a file with syntax errors, nor inside a `try` that catches `NameError`.

### name::maybe-unbound

**Lint.** A function reads one of its own variables that some paths to the read assigned and
one did not: a path that took another way through an `if` (or `and`, `or`, a conditional
expression), or the first time through a loop.

```python
def normalize(dest, kind):
    if kind == "model":
        constructor = dict
    return constructor  # warning[name::maybe-unbound]: `constructor` may be read before anything assigns it
```

A path ends at `raise`, at an `assert` whose test is false, and at a call that never returns:
`sys.exit`, `exit()`, a function of the project that always raises, or one a stub says returns
`NoReturn`, wherever in a statement the call is written. Not for a path an exception took out of a `try` or `with`, past a loop that did not
go round, or for a read under a condition entered after the paths joined, which is often what
makes sure the name was assigned. Reported once per name.

## Imports

### import::missing-name

**Error, or lint.** `from module import name`, where a file of the project binds `name`
nowhere and has no submodule of that name, no module-level `__getattr__`, and no star import
that may bring it in.

```python
from app.models import Artcle  # error[import::missing-name]: `app.models` does not define `Artcle`
```

So is a name that a module of the standard library has in no version of CPython. It is
`import::maybe-missing-name` for one that some version has or had, though its stub does not list it, and when the only way
the module could get the name is through `sys.modules`. Not inside a `try` that catches a failed
import, nor when any file sets an attribute of that name, nor from a package when the project
reaches `sys.meta_path` or `sys.path_hooks`.

### import::missing-module

**Lint.** An import of a module of the standard library that the
[target version](../cli/#--python-version-xy) of Python does not have: removed by then, or not
added yet.

```python
import cgi     # warning[import::missing-module]: the standard library of Python 3.13 has no module `cgi`: it was removed in 3.13
```

Not inside a `try` that catches a failed import, nor in a branch of an `if` that tests the
version, nor for `distutils`, which setuptools provides. Nothing is said on Python 2. A lint
because a package installed beside the code may provide the module (`legacy-cgi`, say).

### import::circular

**Error, or lint.** Modules of the project import each other, and one reads a name from
another that is still running and binds it only further on: `from M import name`, or `M.name` at
the top level, in a class body, a decorator or a default.

```python
# app/models.py
from app.utils import slugify    # error[import::circular]: `slugify` cannot be imported from `app.utils`:
                                 #   `app.utils` is still running, and binds `slugify` only further on
DEFAULT_TITLE = "untitled"

# app/utils.py
from app.models import DEFAULT_TITLE

def slugify(title): ...
```

An error when the cycle fails whichever of its modules is imported first. It is
`import::maybe-circular` when it fails only from some, and a file nothing in the project imports (a script, say) starts it from one of
those. Only imports at the top level are replayed, and not for a module that may bind names
unseen or defines `__getattr__`. `from package import submodule` always works.

## Ignore comments

[Ignore comments](../ignores/) leave out what is found on their line.

### ignore::invalid

The comment names no rule, or one that does not exist or cannot be ignored, or does not say why. It
ignores nothing.

```python
connect(host)  # duckproof: ignore[type::missing-argument]  # warning: this ignores nothing
```

### ignore::unused

A rule the comment names reports nothing on its line. Not said in a file that does not parse.

```python
connect(host, port)  # duckproof: ignore[type::missing-argument] shows the message  # warning
```

## Information

### reveal::type

**Info.** `reveal_type(expr)` prints what was inferred for the expression. It is not an error,
and is how the tests pin an inferred type.

```python
reveal_type(Point(1, 2).x)  # info[reveal::type]: revealed type: `Literal[1]`
```
