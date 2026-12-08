---
title: "The 68 neither checker catches"
description: "The peewee mistakes neither duckproof nor pyright catches, and the rounds that followed values toward them."
---

## What neither duckproof nor pyright catches

The same 294 peewee mutants, checked by pyright on `peewee.py`: both catch 145, pyright alone 36,
duckproof alone 21, and neither 92. Of those 92, 68 make peewee's own tests fail:

| Mistake                              | n  | What catching it would need |
| ------------------------------------ | -- | --------------------------- |
| Misspelled attribute read, not `self` | 16 | knowing the receiver: parameters such as `ctx` and `model` take whatever is passed, mostly from code outside the file |
| Function renamed where defined       | 16 | nothing, for 10: they override a method a base still has, so callers quietly get the base's. The rest are called only from the tests, or through receivers not known |
| `None` passed for the first argument | 13 | following the value into what is stored: most are kept in an object (`Asc(None)`, `QueryEvent(None, ...)`) and fail later, in another method |
| First two arguments swapped          | 13 | values of different kinds at the call; most are both strings, both nodes, or both unknown |
| Misspelled where `__init__` sets it  | 8  | a warning for an attribute that is set and read nowhere: 6 are private (`self._coerce_x = False`) |
| Misspelled attribute read of `self`  | 2  | knowing the class: both are in `ForeignKeyField`, reached through a descriptor |

A private attribute set through `self` and read nowhere in the project, close to one that is
read, was the cheapest of these, and is now a warning (`type::unread-attribute`). Measured by a
prototype on the yardsticks before it was written, without the closeness it fires 8 times (2 in
rich, 6 in Django), each a reference kept on purpose (`self._base_geom = geom`); with it, none.
The yardsticks stay at 281, Ansible's Python 2 included. A class with `__getattr__` is checked
too: it answers only for what is missing, and in peewee's `Function` it hides the mistake,
answering for `_coerce` when the misspelled assignment left it unset.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask | peewee with its tests |
| --------------------------------- | ----- | ------ | ------ | ----- | --------------------- |
| Before                            | 169 of 263 (112 errors) | 166 of 294 (94) | 152 of 272 (64) | 162 of 270 (78) | 162 (66) |
| After                             | 173 (112) | 177 (94) | 153 (64) | 165 (78) | 173 (66) |

All 30 are warnings, and none is lost. Every one is an attribute misspelled where `__init__` sets
it, among them the 6 private ones of peewee's 68 that neither checker caught.

## Arguments carried into what is called

The rest of the 68 need what a caller passes to reach the body it calls. duckproof already runs a
body with the arguments of each call it can follow, so the question was why peewee's values never
got there. Its objects were unknown from the moment they were made: `Table("users")`,
`ValuesList(...)` and `Select()` all were, wherever they were made. Each of these left the object
being made unknown, and each is now followed:

- **`*args` and `**kwargs` handed on whole.** A call with `*` or `**` was not modelled, so in
  `super(C, self).__init__(*args, **kwargs)` the object escaped to code not followed. A function
  that uses its `*args` and `**kwargs` only to hand them on whole now hands on what it was given,
  when it runs for a call that is followed: the call is followed as if they were written out.
  Decorators' wrappers are the other common case (`def wrapper(*args, **kwargs): return
  func(*args, **kwargs)`). Handed to anything but the project's own function, method or class,
  the call is not modelled, as before, unless nothing is handed on. A tuple, list or dict
  written out and unpacked (`f(*(a, b), **{"k": v})`) is its items written out.
- **`super().__init__()` reaching `object`'s**, which does nothing: it was a call of something
  unknown, handed the object. Only with no arguments, and when every class the object's is made
  of is the project's.
- **`setattr(self, "name", value)`**, with the name written out: it is `self.name = value`.
- **A `__dunder__` that only describes the object** (`self.__name__ = name`, in peewee's
  `Table`): stored like any other attribute, where `__class__` and `__dict__` still make the
  object unknown.
- **`functools.wraps(wrapped)(wrapper)`**, as a decorator in a decorator: `wrapper` itself.

Following more brought out one warning that is not a mistake. `Database.__init__` calls
`self.init(database, **kwargs)`, which closes the connection if it is open and only then sets
`self.deferred`, which `close` reads. Whether it is open is not known (`_state` is a
`threading.local`), so the call was said to fail on some path. A missing attribute that a method
of the object's class sets is now left out of what may fail on some path: it says when methods
run, not that the name is wrong. It is still an error on a path certain to be taken.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask | peewee with its tests |
| --------------------------------- | ----- | ------ | ------ | ----- | --------------------- |
| Before                            | 173 of 263 (112 errors) | 177 of 294 (94) | 153 of 272 (64) | 165 of 270 (78) | 173 (66) |
| After                             | 174 (113) | 177 (96) | 153 (64) | 165 (78) | 173 (68) |

The yardsticks stay at 281. One more is caught, in toolz, and three warnings are now errors, two
in peewee and one in toolz: what was found through a constructor is now proven. One toolz error
is a warning: with more of toolz
known, its test `test_introspect_builtin_modules` is seen to hand every class in `toolz.functoolz`
to code that is not followed (`vars(mod)`), `curry` among them. peewee takes 4.0 seconds, from
3.1, following calls that it did not before; Django, Ansible and rich take no longer.

So the values now reach far more of the project, but none of the 68 is caught by it yet. In
peewee's tests, what is made reaches the code the mistakes are in through `self` of a
`unittest.TestCase` subclass (`self.assertSQL(query, ...)`), and `self` there is unknown, the
class being built on one from outside the project. That is next.

## Tests run as unittest runs them

Once a module is imported, unittest makes an object of each class in it built on
`unittest.TestCase` for each of its test methods (those whose name begins with `test`), runs
`setUp` on it, then the method. The checker now does the same once a module has run: each test
from the state the module left, on a new object of the class whose attributes from
`TestCase.__init__` are not known, within one module statement's budget for the file's tests
together. So `self.assertSQL(query, ...)` is followed with the query the test made, as a call
in the project's own code is. A test run through a decorator (peewee's `@requires_models`)
runs through what the decorator made; one skipped by `unittest.skip` or made an expected
failure is not run, since the stub does not say what the decorator gives.

What fails is reported at the test's `def` (or at the class, for a test it inherits from
another file): `type::failing-call` if it fails on every path, `type::may-fail` if on some.
`with self.assertRaises(...)` is unittest's own context manager, which may swallow what is
raised, so a test that expects the failure is not reported. Nor is a failure the file already
reports, at its own line or as what a call there fails by: a test calling a function the
definition already showed fails adds nothing. What the tests do to the project's classes and
functions (patching one, handing one to code not followed) is undone once they have run: it
happens only when the tests run, and the rest of the project is checked as if they had not.
The first version left it, and lost a warning in peewee itself.

The ground truth checks this too: `tests/ground_truth.py` runs each fixture's `TestCase`
classes with unittest, and an error the checker reports at a test that passes is a false
error. Both in `unittest_runs.py` are seen to fail.

| Mutants of peewee, checked with its tests | Caught, error or warning | Errors |
| ----------------------------------------- | ------------------------ | ------ |
| Before                                    | 173 of 294               | 68     |
| After                                     | 173                      | 68     |

The yardsticks stay at 281: none of the projects' own tests is reported failing. peewee
takes 5.1 to 5.8 seconds, from 4.0; the others take no longer. Three mutants already caught
are now also reported at a test that reaches them; none of the 68 is caught.

That is because what the tests make is still not known by the time they hand it on. peewee's
query methods (`from_`, `where`, `join`, 69 in all) are wrapped by `@Node.copy`, which calls
`self.clone()`: `obj = self.__class__.__new__(self.__class__)`, then
`obj.__dict__ = self.__dict__.copy()`. Neither is followed, so `users.update(...).from_(vl)`
is unknown, in a test or anywhere else. Following a copy made that way is next.

## Objects copied through `__dict__`

peewee copies a query before each of its methods changes it (`@Node.copy`), with
`obj = self.__class__.__new__(self.__class__)` and then `obj.__dict__ = self.__dict__.copy()`.
Neither was followed, so a query built by chaining (`users.update(...).from_(...)`) was unknown.
Both now are:

- **`cls.__new__(cls)`**, for a class of the project with no `__new__` of its own or inherited,
  and no base outside the project or metaclass: `object.__new__`, which makes an object of the
  class with nothing set on it.
- **`obj.__dict__ = src.__dict__.copy()`**, or `dict(src.__dict__)`: `obj` has what `src` has
  set on it, the same values under the same names. Only for two variables that each hold one
  object, of classes that keep what is set on them in `__dict__`: not one with `__slots__`,
  `__setattr__`, `__getattribute__`, or a base outside the project.

Following the copy into peewee's `Context`, which renders a query, turned up four more things
that made an object unknown for no good reason. Each is now followed:

- **`del mapping[key]`** was a statement the checker did not model, and what the function
  returned was then unknown (`Context.__call__` deletes from its `**overrides`). It runs
  `__delitem__` on an object, and leaves a list or dict holding what its type says.
- **A call with unpacking that is not known** (`self.state(**overrides)`, where `overrides` is
  used for more than handing on) was an expression not modelled, which hands every name it
  reads to code that is not followed: `self` too. It is now a call of code that is not
  followed: what is handed to it may change, and a method's object with it, but nothing
  else.
- **A value set on the object itself, called** (`self.state()` where `__init__` set
  `self.state`), is not handed the object, as a method of its class is. Nor can it already hold
  it: code that had the object would have made it unknown. So the object is kept.
- **Arguments handed on to an object with a `__call__`** (`self(scope=scope, **kwargs)` in
  peewee's `scope_values`) are followed into `__call__`, as they are into a function.

| Mutants, caught (errors) | toolz     | peewee    | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | --------- | -------- | -------- | --------------------- |
| Before                   | 174 (113) | 177 (96)  | 153 (64) | 165 (78) | 173 (68)              |
| After                    | 177 (114) | 178 (97)  | 156 (66) | 165 (78) | 177 (73)              |

The 281 yardstick findings stay, and Ansible gains one warning: in `ec2_asg.py`,
`module.exit_json(changed=changed, **asg_properties)` was an expression not modelled, whose
names were not looked at. `asg_properties` is assigned only when the state is `present` or
instances are replaced; it is read when the state is `absent` too, after `exit_json`, which
does not return, though the checker cannot see that. A warning, as `name::maybe-unbound` is.
The times are as before.

None of the 68 is caught yet. The four mutants of peewee newly caught with its tests are ones
pyright catches too. A rendered query is still unknown, one layer down: the keys of an
`Update` are columns found by `getattr(table, name)` with a name from `**kwargs`, or through
`table.c`, a descriptor whose `__getattr__` makes them. An item whose key is unknown hands the
`Context` to code that is not followed (`item[0].get_sort_key(ctx)`), and the rest of the
query renders against an unknown context. Reading an attribute by a name that is not known is
next.

## Attributes answered by the project's own code

peewee makes every column through code that answers an attribute read: `table.c` is a
descriptor (`_DynamicColumn.__get__`) giving a `ColumnFactory`, whose `__getattr__` makes a
`Column` for any name. Such a hook ran unseen, and the object it was read from, with all it
held, was forgotten. Now, where the class and the hook are the project's (no `__getattribute__`,
no base outside the project, nothing changed unseen):

- **`__getattr__`** is followed with the name, when neither the object nor its classes have
  it, and `obj.name` is what it returns.
- **`__get__`** of a descriptor the class holds (an object of a class of the project's with a
  `__get__`) is followed with the object and its class. What the object has itself comes
  first, unless the descriptor also has `__set__` or `__delete__`.
- **`getattr(obj, name)`**, where `name` holds one of a few known strings, reads each, through
  these hooks too. And a `**kwargs` a followed call makes is keyed by the names the keywords
  were given under, so `for key, value in kwargs.items(): getattr(table, key)` reads the
  column that keyword names.
- **`__hash__` and `__eq__`**, and the other methods Python may call on its own (putting an
  object in a set, a key in a dict, formatting it), are followed with the other operand not
  known. One that changes nothing that existed before it ran (peewee's `__hash__` returns what
  the object holds; its `__eq__` makes an expression) leaves the object as it was, however
  often it runs. One that changes something still runs unseen and the object is forgotten: the
  ground truth caught a first version that took such a change to happen for certain.
- **A comparison method of the project's** gives what it returns (`users.c.id == 1` is an
  `Expression`), not only a `bool`.

Three things found on the way were wrong rather than imprecise, and are fixed:

- **A comparison with something not known was a `bool`.** Its class may have a comparison
  method that gives anything (a column, an array); it is now not known. So is `==` on an
  object whose `__eq__` is not followed. Signatures that returned such a comparison
  (`(n: Protocol[__lt__]) -> bool`) now return `Unknown`.
- **The free names of a function included the parameters of functions nested in it.** Running
  peewee's `_e` (a factory in a class body whose `inner(self, rhs)` it returns) unseen handed
  on whatever `self` was where it ran: inside a followed `__hash__`, the column itself. A nested
  function now adds only its own free names.
- **`hash((a, b))`** used what it holds as if formatting it, running `__add__` among others;
  it now hashes it.

And a dict key assigned is added, not replaced: assigning `d[k]` never takes a key away, so
`d` keeps holding every kind of key it held.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (73)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |

The yardsticks are unchanged, at 282 with the Ansible warning of the last section, and the
ground truth agrees on all 152 fixtures. peewee takes 5.9 seconds, from 5.4; the others take
no longer. One mutant (`CTE._recursive` misspelled) is now an error rather than a warning.

None of the 68 is caught yet. Columns and expressions are now known, and a dict filled with
them outside a loop is too; but objects made inside a loop and kept in a list or dict (the
columns of an `UPDATE`, as `_merge_column_kwargs` makes them) are forgotten where the loop's
passes are joined: `for i in [1, 2]: d[K()] = 1` leaves `dict[Unknown, ...]`. Rendering a
query goes through such loops at every turn. Keeping what a loop makes, as one object that
stands for any of them, is next.

## Why each is still missed

13 of the 68 are caught now; this traces the other 55 in the checker, not by how peewee's tests
fail. For each, the line Python raises at was found by running its first failing test, and a
build that logs every expression inferred on that line showed what the checker sees there: never
reached while a test runs, reached with the value not known, or reached with the wrong value
known and nothing reported. A miss counts against a language feature only when it comes down to
one; the rest are limits of the checker's work, checks it does not make, or mistakes no checker
of Python can see.

| Cause | n | Mutants (line in `peewee.py`) |
| ----- | - | ----------------------------- |
| Out of reach | 13 | The database rejects the SQL: 931, 1687, 3718, 4157 (swapped), 4197, 6174, 6411 (`None`), 8740. It hangs: 8656. The assertion compares what the database or threads give back: 285, 4157 (`None`), 4273, 5245 |
| No check for the mistake | 5 | SQL or values built in Python, compared by `assertEqual` or `assertSQL`: 1570, 1739, 7096, 3512, 3872. Catching them needs `str` methods and `''.join` folded, and `assertEqual` declared to fail when two known values differ |
| What the tests' run is limited to, first | 33 | The failing test does not run: its `setUp` or body is cut by the 10,000 a test gets, or `tests/models.py` uses up the 2,000,000 its tests share before reaching it |
| Raised while the tests are imported | 3 | 6856, 7511: `pwiz.py`'s `column.primary_key = False`, imported by the tests, means no class may be taken to lack `primary_key`, and every model with a `Meta` is made unknown. 6680 is not traced yet |
| `any` and `all` did not go through a generator | 1 | 2316, fixed in this round: `any(cte._recursive for cte in ...)` now goes through it |

**The limits first.** With the budgets as they are, 547 of peewee's 1,884 tests run to the
end in the checker; the `setUp` of 771 is cut (`ModelTestCase.setUp` creates the tables of the
models it requires, which is a long way to follow), and the body of 421. Raised to 200,000 a
test and 40,000,000 a file, every `setUp` is followed and 1,677 tests run to the end, but
peewee takes 162 seconds rather than 14, and none of the 33 is caught: behind the limit,
each comes to something not known before the line that raises.

**Behind the limit.** What stops them, as far as traced:

| What | Mutants | Status |
| ---- | ------- | ------ |
| The contents of a subclass of `dict` are not tracked: peewee's `OP = attrdict(EQ="=", ...)` gives `Unknown` for `OP["EQ"]`, so `OP.EQ_x` raising `AttributeError` through its `__getattr__` is not seen | 3549, 355, 5840 | Confirmed with a small example; a language gap |
| `len(None)` is `int`, not an error | (none of these) | Confirmed; a gap. `len` of a value that only may be `None` (2740, 1227) is not reported by choice, as an attribute read on one is not |
| `model` in `create_tables` and `drop_tables` is `Unknown`: `sort_models` gives `list[Unknown]` for models related by a foreign key, and `_meta.refs` is `dict[Unknown, ...]` | 4114, 4118 | Traced and fixed in the next round, [Foreign keys and model lists](#foreign-keys-and-model-lists); 4114 is caught |
| peewee's rendering context `ctx` is `Unknown` | 2845, 6411 (swapped) | Not traced |
| The cursor `sqlite3` gives is `Unknown` where peewee executes SQL | 8301, 4431 | Not traced |
| A field read through its model class (`JM.data`, `Bits.is_favorite`) is `Unknown` in the test | 6462, 5923 | Not traced; reading a descriptor through a class runs its `__get__` since this round |
| Objects a query gives back | 8041 | Not traced |
| `conn` is `None` and `conn.create_function(...)` is `Unknown`, unreported | 4225 | Not traced; on `None` written out it is reported |
| `(existing,) + expressions` with `expressions` `None` on one path | 2642 | A value that only may be `None`, as above |
| Not reached in a test even with the limits raised | 3211, 2972, 7075, 7050, 8167, 9381, 3917, 3941, 9541, 6303, 3294, 4503, 9045, 7972, 9594, 6552, 9377 | Not traced |

So the next work on the 68 is in the language, not in the limits: what peewee's `setUp` follows
has to stay known before raising the limits buys anything.

## Foreign keys and model lists

`model` in `create_tables` came to three things, none of them the recursion in `sort_models`, nor
dicts keyed by objects as such:

- **`collections.defaultdict` was not declared.** peewee's `add_ref` keeps each foreign key with
  `self.model_refs[rel].append(field)`: the list read for a key not yet held was not known, and
  appending to it handed the field to code not followed. A `defaultdict` is now a dict that,
  for a key it may not hold, calls its factory (a builtin class such as `list` or `int`, or a
  function of the project), keeps what it gives under the key and hands it back.
- **Hashing a key ran its hooks unseen.** `ForeignKeyField` defines `__getattr__`, which counted
  as a way to have `__hash__` and `__eq__` the checker could not see, so `self.refs[field] = rel`
  forgot the field. Python looks those up on the class, never through `__getattr__`; the
  field's own `__hash__` is followed now, and the field is what it was.
- **A method of one of several dicts was code not followed.** In `sort_models`, `model` is one
  of the models it is handed, in an order not known, and `model._meta.refs.items()` is a method
  of one of several dicts. It is now called on each from the same state, and what each gives
  and may change is joined.

`_meta.refs` is `dict[ForeignKeyField, type[Post]]`, and `sort_models([Note, Post])` gives
`list[type[Post] | type[Note]]`. `any` and `all` over items not known one by one now stop as a
loop's `break` does: the first version merged in the state from before the generator, which
made `None` passed as what it goes through only a warning (peewee's 274, in a file alone).

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 185 (118) | 178 (99) | 156 (66) | 168 (79) | 13 of the 68 (9)      |
| After                    | 185 (118) | 178 (99) | 156 (66) | 168 (79) | 15 of the 68 (10)     |

The two are 2316 (`_recursive`, through `any`) as an error and 4114 (`create_table`) as a
warning, found where `bench.py` creates its tables. The yardsticks are unchanged. Inside a test,
`model` is still `Unknown`: what `setUp` hands `create_tables` is `self.requires`, through an
object of the test class, for `self.database`, which is one of the seven database classes the
tests may use. That is next.

## Tests run after one `setUp`

A test of peewee's `ModelTestCase` starts with `setUp` dropping and creating the tables of the
models it requires: some 750 calls for two models, where a test had 10,000, so 100 calls, for its
`setUp` and body together. `setUp` was cut, and the test never ran. It is the same for every
test of the class (the same class, the state the module left, a new object whose own attributes
are not known), so it is now run once for them all, with 200,000, and each test starts from what
it leaves, with its 10,000 for the body. All 396 classes' `setUp` is followed now, and 1,212 of
the 1,884 tests run to the end, from 547.

Running more of the tests showed two things the checker did not know, which it now does:

- **`isinstance` with a builtin class did not narrow.** bottle's `route` turns a string into a
  callback with `if isinstance(callback, basestring): callback = load(callback)`, and its tests,
  now run after their `setUp`, were taken to hand `load` a function: two false warnings.
  `isinstance` now narrows by any class it can decide, a builtin class included.
- **A builtin class read as a value was not known.** bottle's `basestring = str` held `Unknown`;
  it holds `str` now, and narrows as `str` does. A builtin class called by its own name in a way
  not modelled is still code not followed: through typeshed's stub, `dict(changed=False)` in
  Ansible's Python 2 code was a Python 3 `dict`, without `iteritems`.

The yardsticks are unchanged, and so is peewee's time. None of the 68 more is caught: inside a
test, peewee's database is lost. Making a model's table runs
`setattr(self, column, Column(self, column))` for each of its columns, whose names come out as
`str`, since two strings of one kind widen; a value set under a name not known may be any of the
table's attributes, so what the table holds, its database among them, is given up. Keeping the
names known, or what is set under names not known, is next.

## Column names kept

The names of a table's columns were `str`: a value that may be one of two strings widened to any
string. Up to eight different strings now stay apart, as a dict's keys already did, except where
the passes of a loop are joined, where a string still changing from one pass to the next widens
so that the loop settles. peewee's `[field.column_name for field in self.sorted_fields]` is
`list[Literal["id"] | Literal["content"]]`, and eight snapshots of the fixtures name the strings
they used to call `str`.

Two things stood between that and `setattr(self, column, Column(self, column))`, both fixed:
peewee's `Node.copy`, a `staticmethod`, was taken to take what is assigned under its name, as a
`property` does, which made every `setattr` on a table code not followed; and a class defining
`__getattr__`, which has no say in what is assigned, kept `setattr` from going by name.

The yardsticks, the time and the mutation numbers are unchanged. The database is still lost:
with `column` one of two names, each is set on a path of its own, and where the paths join an
attribute set on only one of them is dropped, and what it held given up: a `Column`, which holds
the table. Marking an attribute as one that may be there, as a dict's entries are, is next.

## Attributes that may be set

An attribute set on only one of the paths that join is kept now, as what that path set or not
set at all, the way a dict's entries are. A read of it raises or gives what was set (or what the
class has under the name), and the object keeps everything else it holds. A name no path sets
is still reported, since the object is no longer marked as possibly holding anything.

In peewee, a model's table and its columns, and its database once its tables are made, are
known where before they were given up: `User._meta.table.username` is a `Column`, and
`User._meta.database` is still the `SqliteDatabase` after `db.create_tables([User])`. The
yardsticks, the time and the mutation numbers are unchanged: 15 of the 68 are caught. The next
thing given up is a model's object once it is saved: after `u.save()`, `u` is not known, so
what a test does with the rows it made is not followed.

## The model object kept through `save`

Tracing why `u` is not known after `u.save()` found three things that gave up a model's object,
or its class with everything it holds, each fixed:

- **`getattr` under a name worked out.** `Model.get_id` is `getattr(self,
  self._meta.primary_key.safe_name)`. A name that was neither written out nor a variable
  holding known strings made the call code not followed, and `self` was handed to it. The name
  is now evaluated, and each known string it may be is read.
- **A property's setter.** `u._pk = pk` assigns through `_pk`'s setter, which was not kept on
  the property: the object was handed on. The setter is kept now, and followed.
- **`getattr` of a class under a variable holding a known name.** `_normalize_data` reads
  `getattr(cls, key)` in an `except KeyError:`. With `cls` a class, that was taken as reading
  some attribute of it, which hands on everything the class holds, `_meta` among it. A
  variable holding known names is now read by them, from a class as from an object.

The next thing given up is in `try`: where the handler starts, every object the body changed is
forgotten, since the checker does not know how far the body got. `_normalize_data` builds the
query's data in a loop inside a `try`, so that dict comes out not known, and with it which
columns the insert names: `getattr(self.table, c)` in `_generate_insert` then reads some
attribute of the model class, and hands on what it holds.

## Handlers start where the body was

A handler used to start from the body as a whole: every object the body changed was not known
there, nor after the `try`. Python raises at some point of the body, so a handler now starts from
where some statement of it began or ended, at any depth. A statement that follows no function
body changing what was there leaves each object it changed as it was or as it is after it, its
stores being its own; one that does may leave what it changed part way, and that is not known.
peewee's `_normalize_data` now gives the insert's data known, keyed by the model's fields, and
`u` stays a `User` through `save`. The model's database is still lost where the insert runs.

## What the insert runs into

Past `_normalize_data`, the insert's SQL is made by `_generate_insert`, and two more things gave
up the model's database there. `columns.extend(set(defaults) - set(columns))`, with no defaults,
made the columns `Unknown`, since extending a list with nothing added an element not known; it
now leaves the list as it was. Then each column's `get_sort_key(ctx)` was asked of something
not known, which handed it the rendering context and what it holds.

What is left is the limit on work: rendering one insert takes more than the 10,000 steps a
call gets. A call cut there is taken from its summary, which gives up the database. With a
larger limit, the column list renders with the database kept, but the whole insert still does
not, and `rows[0]` in `_generate_insert` is taken to be possibly a `TextField`, a false warning
to look into before the limits are raised.

## The budget, measured again

The false warning a larger limit showed came from `_query_type`: `isinstance(self._insert,
Mapping)` was not decided for a dict, so the insert was taken to be possibly one of many rows,
and the dict itself gone through as the rows. A builtin value is now an instance of a class of
the standard library its type's stub inherits from (`dict` of `Mapping`). `object()`, which
peewee's `SENTINEL` is, is now a new object of `object` itself, never the same object as a
string, number, collection or object of the project, and not callable.

With these, the limits were raised ten times (100,000 a call and a test, 20,000,000 a file):
peewee took 125 seconds rather than 17, and 16 of the 68 were caught rather than 15, the one
more at 2845. Raising the limits is not worth that. What stops the insert now, with any limit,
is a dict keyed by objects: a row keyed by the model's fields is known only by what its values
may be, not by which key holds which, so `row.get(field, SENTINEL)` may give the sentinel, and
what the insert renders is not known from there.

## Dicts keyed by objects

A dict is now followed key by key under objects too, where each is exactly one object, as
under strings: a row keyed by the model's fields knows which field holds which value. Looked
up by one of its keys, a dict finds it, by identity. An object whose class defines no `__eq__`
is equal to no other key, so one that is not a key is not there. peewee's fields define
`__eq__` (it builds an `Expression`) and `__hash__`, and an object that does may be equal to
another key, as two points of equal coordinates are one key to a dict: what is put under
either key may then be under the other, and how many keys the dict holds is not known. That
much is certain without working out hashes, and is what the insert needs:
`row.get(column, SENTINEL)` is the value, never the sentinel, and each cell is a `Value`. A
loop that puts in a new object each time round would add a key each pass, so there the dict
is followed by the join of its keys and values, as before.

With the limits as they are, the 68 stay at 15, and one more is caught with an error rather
than warnings (8013, `None` handed to `_populate_unsaved_relations`). With the limits raised
ten times, the model's database is now kept through the whole insert, but the 68 are at 16, as
before: the only one of the 68 in the insert's code (2972) is in `_default_values`, which an
insert with data never reaches. What the insert gains is precision, which a mutant elsewhere
may need; the limits stay as they are.

## Subclasses of dict, and keys not there

Three of the 68 (355, 3549, 5840) misspell an operation of peewee's `OP` or `DJANGO_MAP`, which
are `attrdict`s: subclasses of `dict` whose `__getattr__` looks the name up as a key and turns
the `KeyError` into an `AttributeError`. Catching them takes three things, now done:

- **A subclass of `dict` holds a dict.** Each of its objects holds one, which subscripting, `del`,
  `len`, `in`, going through it, truth and `dict`'s methods go to, unless the project's classes
  define them; `isinstance(obj, dict)` holds. Calling a class with no `__init__` of the project's
  fills it as `dict(...)` would. Not where a class of the project comes after `dict` in the order
  attributes are found in, where `dict`'s own would hide it. `dict(...)` with keywords, which
  `attrdict(EQ="=")` is built as, was not followed either, and now is.
- **A key a dict certainly does not hold raises `KeyError`.** It is an error where nothing
  catches it (only where the lookup is certain to be reached), and `except KeyError` and
  `except LookupError` catch it.
- **An attribute whose `__getattr__` returns on no path, each way out a `raise AttributeError`,
  is missing.** `OP.LIKE_x` is reported as `attrdict` having no attribute `LIKE_x`.

The new error found three false findings in the yardsticks, each a place where what a dict holds
was known wrongly. Assigning an item to a value that may be `None` (Django's `klass_info`) did
nothing at all; it now puts the item in the dict, as `None` raises. A function handed on, inside
a call, to code not followed (peewee's `on_commit`, through `_connect`) was taken to reach the
variables of the call it was handed on in, not those of the function that made it, and so did
not give up on the `state` dict it changes; it now does. And a key looked up on a path that a test
of what the dict is decides (toolz's `nth` on a `dict`, which `isinstance(seq, Sequence)` keeps
from that path) is not reported. Two smaller fixes came with these: a `return` whose value raises
into a handler returns nothing, and an assignment whose value or target raises into one assigns
nothing.

Python 2's `dict` methods (`has_key`, `iteritems` and the like), which typeshed does not list,
are no longer reported missing: with `dict(...)` followed, ansible's `dict(changed=...)` handed to
a function calling `iteritems` was one.

None of the three is caught yet: each is reached through `convert_dict_to_node`, which picks the
operation by `key.rsplit('__', 1)`, not folded, in tests the limits cut. The fix for functions
handed on in a call costs one more: a decorator's wrapper (`bench.py`'s `timed`) now reaches the
function it wraps under its own name, rather than whatever another frame had under it, so a
summary of the wrapper applies what the wrapped function does, and the database `bench.py`'s
`db.drop_tables` is called on (4116) is no longer known there; 8013 is caught with a warning
again, not an error. The 68 are at 14. Elsewhere, bottle has one more caught (2101, with a
warning). ansible takes 6.0 seconds rather than 4.5: its modules' argument specs, built with
`dict(...)`, are now known key by key, and gone through one key at a time.

## Why 4116 is lost, explained

Most of what stopped the 68 came down to the same thing: something not known, handed a peewee
object, which gives up on all the object reaches, and from a model, a query or the rendering
context that is the database. Finding where each time took reveals, logging builds and
backtraces. `duckproof check --why` now does it: each `reveal_type` says, for every object in what
it shows that was given up on, where, why and through which calls.

On `bench.py` with 4116's mutant, `reveal_type(db)` after `insert()` says that `insert()` was
taken from its summary, which says `_atomic.__init__` sets `self.db = db` on the `_atomic` that
`db.atomic()` makes inside the call. A summary does not keep the objects a call makes, so what is
set on one is given up on, and that is the database. That is the next thing to fix.

Keeping the objects a call makes in its summary, as one object for each place a class is called
there, was tried, and not kept. `--why` followed each step. With it, `bench.py`'s `inner`, the
benchmark's timing wrapper, has a summary that no longer settles in the 8 rounds it is given (the
objects made reach their class's methods), so the call is taken as code not followed, which is
worse. With 32 rounds it settles, and the database is then lost one step on: set on the
`_transaction` that `_atomic.__enter__` makes, which was itself given up on in the summary of
`_populate_unsaved_relations`, as held in something it made. That is how summaries pool what they
follow: what any attribute of a name may be set to is one pool, and what any collection may be
given is another, so the `_transaction` pushed on the database's stack of transactions is taken
to be among the items of every collection the summary reads, `self.__data__` among them. Getting
4116 back through summaries needs them to keep what each object holds apart, which is a change to
how summaries work.

## pwiz, explained and fixed

`--why` now explains classes too: `reveal_type(User._meta)` says why `User` is not taken to be as
its definition says. With `pwiz` imported, every model lost its `_meta` and its database. The
chain, in three runs: `pwiz` assigns `column.primary_key = False`, so no class can be taken to
lack `primary_key`, and `ModelBase`'s `getattr(meta, "primary_key", None)` was `Unknown`; the
primary key was then a value not known, `field.bind` was called on it, and the model was handed
to code not followed. Two changes fix it. An attribute a class does not have as defined, but that
the project assigns on something other than `self`, is now what those assignments give when each
gives a literal (`False | None` here). And `x is False` and `x is True` narrow, as `x is None`
does: each is one object, so `ModelBase`'s `if pk is not False` leaves only the field. With
`pwiz` imported, `User._meta` is `Metadata` and its database `SqliteDatabase` again.

The 68 stay at 14: 6856 and 7511 have a second cause, not `pwiz`'s. In the tests, `TestModel` is
given attributes under names not known, by `Field.bind`'s `setattr(model, name, ...)`, where
`name` is the primary key's, `deepcopy(base_meta.primary_key).name`, and not known. That gives up
every model's `_meta` in the tests' modules. Why the copied field's name is not known is a value,
which `--why` does not explain yet.

## Models with a Meta, in the tests

In the tests every model with a `Meta` lost its fields, `TestModel` included. Since `pwiz`
assigns `primary_key = False` somewhere, any `Meta` may hold it, so `ModelBase` goes two ways:
with a primary key named `"id"`, and with none, where its name stays `None`. After the join,
`pk_name` is `"id"` or `None`, and `setattr(model, pk_name, ...)` took a name not known. A name
that may be `None` or a number is now one of the others, as `setattr` raises `TypeError` for
those, and `TestModel` keeps what it has. The 68 stay at 14: on the way without a primary key
`TestModel` has no `id`, a class attribute set on one way only is `Unknown`, so `TestModel.__dict__`
is not known key by key, and `ModelBase` copies its fields into each subclass (`Note`, `User`)
under names not known. The next step is class attributes that may be set, kept as what one way
wrote or what the class defines, as objects' attributes are.

Class attributes that may be set are now kept: where two paths meet and only one wrote an
attribute, it is what that path gave it or what the class had, which may be nothing. A metaclass
namespace that may hold a name gives the class the same, rather than making it a class given
attributes under names not known. `TestModel.id` is a `FieldAccessor`. The many-to-many models
still lose their `_meta`: on the way where `pwiz`'s `False` may be the primary key, the
`AutoField` is not bound, so its `name` is `"id"` or `None`, and the subclass's copy of it has a
name not known.

With the tests' models kept, peewee's `setUp`s are followed to the end (383 of 390), where before
most gave up at once: they create the tables of the models each test needs. That is about 30
seconds more of the 52 peewee now takes, up from 17. The 68 stay at 14.

Most of that time was one cost repeated: the tests' database is one of seven backends, picked by
an environment variable, so each call on it inside a `setUp` is followed for each of the seven,
and every test class sets up from the same state. With the database fixed to one backend, peewee
takes 30 seconds. Calls followed to their end are now remembered while tests run, and taken
again when made with the same arguments from a state the same in all they read: 52 seconds
become 45, with the same findings and the same mutants caught. Two thirds of the calls not
taken again differ only in objects made afresh for each call (an `__init__` given a new `self`);
matching those would mean matching objects by what they hold, which is not done.

Matching calls made with objects made afresh was tried, and not kept: each object handed then
paired with the one handed now, each object read compared but for names, and no object paired
that a module, a kept frame or a class names directly. It took twice as many calls again (9,758
rather than 4,987), but those are cheap to follow (an `__init__` given a new `self`, `clone`,
`__enter__`), and pairing cost more than it saved: peewee took 47 seconds rather than 45. Where
the time goes is joining states: a call on the database is made for each of the seven backends,
and the seven states it leaves are joined, whether or not each call was taken from what it did
before. Remembering a call saves following it, not joining what it leaves.

A `defaultdict` a remembered call made, made again, lost its factory, so reading a key it did
not hold was a key it did not hold; it now keeps it.

A review of remembering found calls taken again where following them would not have done the
same, each giving a test a finding it did not have, or taking one away:

- A call that made a class gave the same class each time it was taken again.
- The factory of a `defaultdict` made again was still the method of the object made the first
  time, not of the one made now.
- A function whose `__defaults__` were changed since was taken to give what it gave before.
- What is wrong inside a call is reported only where the call is reached on every path. A call
  first made under a test of unknown outcome, so reporting nothing, was taken again where it
  is certain to be reached, and its failure was lost.
- A `__getattr__` that always raises `AttributeError` says the attribute is missing by the
  `raise` statements it reaches, which a call taken again did not count.
- A loop that does not settle gives up on every object there is, and a call taken again did not.
  The store could look no different after giving up a second time, so the count of times is
  what is compared.
- A call of a function already running is cut short. A call remembered while it was not was
  taken again while it was.

None of these is taken again now: the place in the callers' paths is part of what a call is
made with, a call that made a class or gave up on the whole store is not remembered, nor one
inside a `__getattr__`, and one is taken again only while no function has been altered or
replaced since and none it called is running. Its callers' frames are compared too, if it ran a
closure, which may read and write them. peewee takes 46 seconds rather than 45, with the same
findings: 4,231 calls are taken again rather than 4,987.

## A review of the missing-key error

A review of the error for a key a dict certainly does not hold found it raised where Python
raises nothing. Each was a place where what a dict holds, or may come to hold, was known wrongly:
before the error, such a lookup gave a value that was vague, not wrong.

- **Keys equal by what they hold.** An object whose class defines no `__eq__` was taken to be
  equal to no other. A `@dataclass` writes one that is not in the class body, and Python 2's
  `__cmp__` does the same work; an object of a class that was decorated, or defines `__cmp__`,
  may now be equal to another.
- **Plugins.** `importlib.import_module(name)` or `__import__(name)`, with a name worked out as
  the program runs, may run any module of the project that has not run yet, which is how
  plugins fill a registry. The objects the modules that have run hold are now given up on there.
  What their names are bound to is kept: given up on too, peewee's `multi_types`, a tuple of
  classes that `isinstance` decides with, was not known in `Value`, and nine warnings appeared.
- **What Python puts in a class's namespace.** `__module__` and `__qualname__` in what a
  metaclass is handed, and `__module__`, `__doc__`, `__dict__` and `__weakref__` in a class's
  `__dict__`, are there now, each of the type Python gives it. Those only some versions put
  there are not, so that a metaclass going through the namespace is still followed key by key.
  Unknown values in their place made peewee's `ModelBase`, which goes through each base's
  `__dict__` asking `isinstance(v, FieldAccessor)`, lose its models: peewee took 18 seconds,
  having given up on most of what it took 46 to follow.
- **A class attribute set on one path.** Where the other path met it, the attribute was what
  the class gave under the name before, found through the classes it inherits from, and kept
  as the class's own: what a base was given after was hidden. It is now what the class itself
  held before, and where that is nothing and a base has the name, `Unknown`.
- **A generator expression** not gone through at once runs later, when its dict may hold the
  key; **a copy of a `defaultdict`** is one too, with its factory; and **an item put into one of
  a few objects** is put by each one's `__setitem__` from the same state, and what each leaves
  joined, where before what each held was given up on and the `__setitem__` never ran.

Still to do: a closure handed on inside a call misses what a helper of its home frame does, and
a variable of a frame two up; a module changed through `sys.modules[__name__]` is not seen; and
`dict(x, key=...)` copies `x` before the keywords are evaluated.

The yardsticks find what they found before, the same mutants are caught, and the 68 stay at 14.
ansible takes 7.8 seconds rather than 6.0: its plugin loader imports by name, and each time gives
up on what its modules hold.

## The rest of the two reviews

The rest of what the review of the missing-key error found, and of what a review of `--why` and
remembered calls found, is done:

- **A closure handed on inside a call** reaches what it would reach called. A name its home frame
  does not bind is found in the frames of the functions around that, as when it runs: a hook
  defined in `mid` writes the `state` of `outer` around it. A function its home frame holds is
  taken to run too (a hook that calls a helper beside it), where before it was left out so that
  a decorator's wrapper would not give up on what it wraps: the yardsticks find the same with
  it in.
- **`sys.modules[__name__]`**, and `sys.modules["pkg.mod"]` for a module of the project, give
  the module itself, so what is set through them is in its names. One read by a name not known
  or by a method may be any module that has run: the objects they hold are given up on, and
  their names kept. Setting the names aside as well made bottle, which ends with
  `sys.modules.setdefault('bottle', sys.modules['__main__'])`, lose what its last lines read,
  and playhouse's `flask_utils`, reading `sys.modules[path]`, lose peewee's `Proxy`: a false
  warning.
- **`dict(x, b=x.pop("a"))`** evaluates every argument before it copies `x`, and **`update`**
  puts in what it is given by keyword, where before it gave up on the dict.
- **Python 2's `has_key` and `iteritems`** on a subclass of `dict` with a `__getattr__` that
  raises (peewee's `attrdict`) are found on the dict, not asked of `__getattr__`.
- **`mock.patch("lib.g", return_value=1)`** made `lib.g` replaced, but `lib.f()` still called
  the original through the name and gave its `"s"`. What a patched name holds is now `Unknown`.
- **`--why`**: where paths join, an object is said to be given up on where the path that did it
  did; a value forgotten with everything by a loop that did not settle is marked there; and
  nothing is named or worked out for it when the run does not explain.

The yardsticks find what they found before, the same mutants are caught, and the 68 stay at 14.
`update` keeping what each entry holds, rather than giving up on a mix of values as `Unknown`,
costs ansible half a second: 8.3 seconds rather than 7.8.

## `globals()` kept

`g = globals()` made the module's names unknown where it was called, and what was done through
`g` after that was lost: `g["level"] = "high"` later left `level` what it was, and
`g["cache"]["x"] = 1` left `cache` empty, a false missing-key error. `globals()`, and `vars()`
or `locals()` at module level, and `vars(module)`, are now the module's names as a dict
whenever they are used: what is put in under a name binds it, what is read under one is what it
holds. What is not followed through it is done to the names as a whole: put in under a name
not known, each holds what it did or the value; gone through, what the module holds is given
up on; handed to code that is not followed, the namespace is.

django's `six` ends with `if globals().get("__spec__") is not None:`, which used to forget all
of `six`. Kept, `six.binary_type` is `bytes`, and a warning appeared in `django/views/debug.py`:
`v = pprint(v)` is a `str` by typeshed's stub for `pformat`, and inside
`isinstance(v, six.binary_type)` it was still taken to be one, with no `decode`. A value
declared a builtin type that `isinstance` finds is of a class that type certainly is not is now
not known there. The first version also read `__spec__`, which no statement binds, as absent,
and took the branch for never taken; a name a module may have without a statement binding it is
not known.

The ground-truth harness ran each fixture in a dict that `sys.modules` did not hold, so
`sys.modules[__name__]` was the harness itself, and a fixture using it stopped being checked
there. It now runs each as a module installed as `__main__`.

The yardsticks find what they found before, the same mutants are caught, and the 68 stay at 14.
django takes 4.2 seconds rather than 3.7: what follows in `six` is followed now.
