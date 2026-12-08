---
title: "Following a query to its render"
description: "Rounds that followed a peewee query through loops, builtins and unpacked arguments to where it is rendered."
---

## What a loop makes, and what goes through builtins

[The last section](../the-68/#attributes-answered-by-the-projects-own-code) ended on objects made inside a loop and kept in a dict, as
`_merge_column_kwargs` makes the columns of an `UPDATE`. They were forgotten where the loop's
passes were joined: the dict's new type named one object that stands for all of them, and the
objects it had named were taken to be lost. An object folded into one that stands for any of
its kind is now still named, so `for name in names: d[Column(name)] = name` gives
`dict[Column, str]`.

Following the query further down, to where it is rendered, found six more places where a
known object was forgotten, each general rather than peewee's own:

- **Builtins that go through an object** (`list`, `tuple`, `sorted`, `min`, `max`, `set`)
  forgot it. They now call its `__iter__` and the `__next__` of what that returns, or its
  `__getitem__`, as a loop does; `next(o)` calls `__next__`. One that certainly cannot be gone
  through is an error, as for a loop, and nothing after it runs.
- **`__iter__ = None`**, Python's way of saying an object is not iterable (peewee's columns
  set it, since they have `__getitem__`), was taken to make it iterable.
- **`sorted(items, key=ctx.column_sort_key)`**, a method of an object as the key, was not
  followed, and neither the object nor the items were known after. It is followed; a key that
  is not followed now forgets the object it is a method of, as it should have.
- **`isinstance(obj, types.GeneratorType)`**, with a class of `types`, was not decided for an
  object of the project's; it is false when the object's class is built only from the
  project's. peewee's `Expression.__init__` asks it of every right-hand side.
- **A closure run unseen** forgot every variable of the call that made it. peewee's operator
  methods are closures (`__lt__ = _e(OP.LT)`, `__radd__ = _e(OP.ADD, inv=True)`); once any
  class built on `ColumnBase` reached code that is not followed, each stood for all of them,
  and `c < 1` built both `Expression(c, ...)` and `Expression(1, ...)`. A closure may change
  the objects it reaches, and rebind what it, or a function in it, declares `nonlocal`; what it
  only reads (`inv`) is now as it was.
- **`d[key]`** with an object as key asked the key for an index, as for a list, and forgot it.
  A dict hashes it instead.

And two that were not modelled at all:

- **`%`** was syntax the checker did not model, so every `"t%d" % n` forgot what it read. It
  is now an operator: the remainder of numbers (with the sign of the divisor, and modulo by
  `0` an error), a string formatted with values, which runs what shows each value, and
  otherwise `__mod__` or `__rmod__`. A string formats the values itself: an object's
  `__rmod__` answers only if it may be a string of a class of its own. `x %= n` is modelled too.
- **`x = f()`** where `f` never returns did not end the path, as `f()` alone does: the
  variable held `Never`, and joined with the other branch, became not known.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |

The yardsticks are unchanged at 282, the ground truth agrees on all 154 fixtures
(`objects_through_builtins.py` and `closures_kept_apart.py` are new), and no project takes
longer. With its tests, two peewee mutants already caught are found in more places, and one in fewer.

None of the 68 is caught yet. An `UPDATE` query, its columns, the dict of what it sets, the
sorted items and the alias manager are now known down to where peewee renders a column inside
`with ctx.scope_column():`. There, `Context.__call__(**overrides)` hands the keywords it was
given on to `self.state(**overrides)` after reading and deleting from them, which is a call
whose unpacked keywords are not known: the state, and so `ctx.scope`, is not known, and every
`if ctx.scope == SCOPE_...` in rendering is undecided. Following a `**` dict of known keys,
each of which may or may not be there, is next.

## Arguments unpacked from what the checker holds

Rendering peewee's `UPDATE` stopped at `Context.__call__(**overrides)`, which reads and
deletes from the keywords it was given and hands the rest on with `self.state(**overrides)`.
Unpacking anything but what was written out, or the `*args` and `**kwargs` the function was
handed whole, made the call one whose arguments are not known: the state, and so
`ctx.scope`, was not known, and every `if ctx.scope == SCOPE_...` in rendering went both ways.

- **`f(**options)`**, last, where nothing else passed runs code (each is a name or a
  constant), and `options` (or `obj.attr`, held by the object itself) holds a dict whose key
  is a known string: that keyword may be passed. A parameter with a default is then the value
  or the default; one without is the value, since where the key is not there the call raises.
  A key that is certainly not there is not passed, so `needs(**{"b": 1})` is missing `a`, an
  error. Into `**kwargs` it goes as a keyword that may be there, and so it stays when handed on.
- **`f(*items)`**, last of the positional arguments, likewise, where `items` holds a tuple of
  known length (or tuples of one length): its items are passed in order. peewee's
  `Entity(*self._path)`.

A dict with two known keys has `str` for its key, as any two strings of one union do, so it is
unpacked as before; peewee's `scope_values(subquery=True)` hands on such a dict.

Four more things found on the way:

- **A method `None` lacks** (`self._update.items()`, where `_update` is a dict or `None`):
  where the object is `None` the call raises, and the path goes on only with the rest. It was
  not known.
- **A method called with `*args`** for a call the language makes (`__exit__(self, *exc)`)
  was not followed, and the object was forgotten.
- **An object made on a later pass of a loop** was taken to be one of those made before it:
  setting what it holds rewrote the object standing for those, and forgot all they held.
  `for k, v in items: out.append(NodeList((k, SQL("="), v)))` forgot every column in `items`.
  An object is now one of those an object standing for several was made from only if it was
  folded into it; one standing for any of its kind (a value from outside) still may be any.
- **The per-call budget** of 10,000 statements is spent before a column is rendered inside a
  followed call (about 15,000 are needed), and rendering a whole query needs more. It is left
  as it is: raising it to 100,000 made peewee take 9.9 seconds rather than 5.9.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 178 (74)              |

With its tests, one more mutant is caught, as warnings: `Field.bind` reading
`self.column_name` misspelled (`TextField` has no attribute `column_name_x`). It is not one of
the 68. The yardsticks are
unchanged at 282, the ground truth agrees on all 155 fixtures (`unpacked_arguments.py` is
new), and no project takes longer.

None of the 68 is caught yet. An `UPDATE` is now known through its loop over the columns and
into rendering; what is left is the budget, and a dict of two keyword names, which the type of
a dict cannot keep apart.

## What stopped the render, and what following it costs

Followed with a budget of 2,000,000 to see past the budget, rendering peewee's `UPDATE ...
FROM` came back `Unknown` at each of these in turn. Each is fixed:

- **`isinstance` on one of several objects.** `NodeList.__sql__` renders `nodes[i]`, `i` from
  `range`: one of the tuple's nodes, not known which. `isinstance(obj, (Node, Context))` was not
  decided, so `Context.sql` also wrapped the node in `Value(obj)`. It is decided now when the
  answer is the same for each object, and none was taken on trust from an annotation;
  `inspect.isclass` likewise. `range(...)` of numbers gives numbers (a list of them on
  Python 2), not `Unknown`.
- **A dict of two keyword names.** `scope_values(subquery=True)` hands `Context.__call__`
  `scope` and `subquery`, which widened to `str`: the state handed on was not known. The keys
  of a dict `**kwargs` makes are now named, up to eight, and stay named when two paths' dicts
  of named keys join. `get` of a key none of them is gives the default.
- **The state popped off the stack.** `self.state = self.stack.pop()` in `__exit__` made the
  stack's elements `Unknown`, and so forgot the popped `State`. What is left after a removal is
  now of the one kind there was, if anything is; of several kinds it is still `Unknown`, since
  a whole kind may be gone. That a collection may be empty after a removal is not in its type,
  so what a list, set or dict's elements lack, where it is handed to code that uses them, is now
  a warning ("it may hold none"), except for one written out there with an element. That also
  stops an error that was not proven: a list appended to on one path only.
- **Recursion that goes nowhere.** Once something was `Unknown`, `Value.__init__` looped over
  its unknown value and made `Value(item)` for each, with the same unknown, at every level up
  to the re-entry limit, and two branches doubled it at each: 8,747 constructor calls in one
  render. A call handed just what a run of that function still in progress was is not followed
  now, as one past the re-entry limit is not. That is what made ansible take 1.9 seconds rather
  than 4.8.
- **Depth.** `Context.sql` is six calls of itself deep in this render. Calls are now followed
  32 deep (from 16), a function inside itself eight times (from three). An unoptimized build
  needs more stack for that: test threads get the CLI's 512 MB (`.cargo/config.toml`).

With all of that, the render reaches `ctx.scope_sourcx` and the mutant is an error, given about
200,000 of budget: some 1,700 calls at 100 each. A call gets 10,000, and that is where it is
left, for these reasons:

- At 300,000, peewee took 7.9 seconds rather than 5.4, and rich 2.1 rather than 0.7. Worse, a
  file's tests share 2,000,000 between them, so a few tests that use all of theirs leave the
  rest of the file unrun: `tests/dataset.py` stopped catching a misspelled `column_name` it
  catches now.
- Charging less for a call (10 or 5 rather than 100, with a budget of 30,000 or 20,000) fits
  the render too, but made peewee slower still (12 seconds): code that runs out of budget then
  makes many more calls before it does, and following a call is not cheap in a large program
  state.
- Through the tests it would take much more: the `UPDATE ... FROM` test is one of 224 in
  `tests/sql.py`, which would need some 45,000,000 between them.

So what stands between the 68 and being caught is now the cost of following a call: making
that cheaper (what is copied and joined back for each) is next.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 178 (74)              |
| After                    | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 178 (74)              |

toolz's `self._should_curry(args, kwargs, exc)` with an argument too many is now an error
rather than a warning, and Flask has one more mutant caught, as a warning. The yardsticks gain
one finding, a real mistake: ansible's `rpm_key.py` calls `self.json_fail(...)`, which
`RpmKey` does not have (it means `self.module.fail_json`), now reported as a warning. The
ground truth agrees on all 156 fixtures (`rendering_followed.py` is new), and Python reaches
573 of 629 revealed types and 114 of 152 errors (from 568 of 624 and 113 of 151). Every
project is as fast or faster: Django 2.8 seconds (from 3.2), ansible 2.0 (4.8), peewee 5.4
(6.2), rich 0.7.

The mutant runs now run in parallel, each worker on its own copy of the project, with the same
results row for row: every project alone in 45 seconds, and peewee with its tests in 10
minutes rather than 39.
