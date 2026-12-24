---
title: "Following peewee's models"
description: "What stops the 68, and the rounds on the project's metaclass, dicts key by key, and models whose base is a model."
---

## What stops the 68

Each of the 68 was put to peewee's own tests to find one it breaks, and then checked with only
that test run and every budget raised a hundredfold (a call 2,000,000, a file's tests
20,000,000): what is still missed then is not for want of budget.

| What happens to the mutant                                  | n  |
| ----------------------------------------------------------- | -- |
| No test breaks any more (peewee's tests have changed)       | 7  |
| Caught already, with the file alone (`type::unread-attribute`) | 5  |
| Missed, in a test of models (`ModelTestCase`)               | 48 |
| Missed, in a test of SQL from tables, or of the database    | 8  |

None is caught by the budget alone. 48 of the 56 left are reached only through models, whose
classes peewee's metaclass `ModelBase` makes: `SalesPerson._meta` and `SalesPerson.first`, set
by it, are `Unknown`, and so is every query built from them. Running a project's metaclass when a
class is made is what most of the 68 wait on. Of the other 8: a renamed override whose base
still has the method (`Ordering.collate`, `ColumnBase.collate`), which raises nothing; `fn`,
whose functions `__getattr__` makes; a table's columns, set with `setattr` in a loop over the
names it is given (`Person.id`); and the `sqlite3` connection under the database tests.

One blocker on the way was general, and is fixed: `getattr(object, "name", default)` handed the
object to code not followed, which forgot it and all it held. peewee's `WrappedNode` asks a
column so for `_coerce`, so every `desc()`, alias and negation forgot the column's table, and
every query on that table after it was `Unknown`. It is now what `object.name` reads if the object
has it, the default if it certainly does not, and either when that is not known
(`getattr_with_default.py`). Flask's `_get_data(None, cache)` mutant, which reads `None.data`
past such a `getattr`, is now an error rather than a warning.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 178 (74)              |
| After                    | 177 (115) | 178 (97) | 156 (66) | 166 (79) | 178 (74)              |

The mutation runs are now in `scripts/mutation/` (`rounds.sh`, see [Mutation runs](../../testing/#mutation-runs)),
with the list of the 68 in `peewee-68.txt`.

### Following the project's metaclass

A metaclass of the project whose only base from outside it is `type` is now followed where the
class statement calls it (`metaclass_made.py`): its `__new__`, with `type.__new__` and
`super(M, cls).__new__` giving the class being made, and its `__init__`. For this, what a class
holds became part of the program state (`class_state.py`): an object a class body stores is one
object, followed whichever way it is reached, and a class given an attribute at module level or
in a call being followed holds it on that path. A metaclass that sets attributes under names it
works out (`setattr(cls, name, accessor)`, as peewee's fields do) may have replaced any of them:
a value the body wrote is then `Unknown`, a method is taken as written, and what is found
through the class is a warning. Where the metaclass is not followed (too deep, a base from
outside), the class is what a class a metaclass makes always was: not known.

peewee's `ModelBase.__new__` needed more along the way, each general: `isinstance` of a class
against its metaclass, and against a class of the project that is not one; `any(test(b) for b in
bases)` over a tuple; `getattr(meta, "database", None)` with a class or `None`; `hasattr` of a
class, and of several values that agree; `dict.pop` of a key the dict cannot hold; a class's
`__dict__`, and an object's where it is only read; `setattr(self, key, value)` on an object, which
no longer hands it to code not followed; `del self.table`, which calls the property's deleter;
`f(**options)` with keys not known, followed with each parameter given what may be one;
`sorted` of nothing; and a loop over nothing at all. And one for speed: a function released to
code not followed is not run unseen again, which it already may be at any time. Without it,
peewee's tests took ten times as long.

`Model` and a model made from it directly now have what the metaclass gives them:
`Base._meta` is the `Metadata` it made, with its database. A model made from one of those
(`class User(TestModel)`) does not: the options it inherits go through a dict whose keys come
from the base's `Metadata.__dict__`, and a dict is tracked by the join of its keys and of its
values, so which option is which is lost, the class `Meta(cls, **options)` names is not known,
and the model is handed to code not followed. Tracking a dict's values key by key is what that
waits on, and peewee's tests make nearly every model that way. None of the 68 is caught yet.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 7 (1)   |
| After                    | 178 (115) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |

The yardsticks report the same as before. peewee, with its tests, takes 7.6 seconds, from 5.9.

### Dicts key by key

A model that inherits from another model (`class User(TestModel)`) gets its options from the
base model's `_meta.__dict__`, in a loop over its keys. A dict was a join of its keys and a
join of its values, so that loop lost which option was which. Now:

- **A dict whose keys are all strings written out is followed key by key**: what each key
  holds, and whether it is certainly there. That covers a dict display, `{}`, `dict()`, a
  class's or object's `__dict__`, a metaclass's namespace and a call's `**kwargs`. Reading,
  `get`, `pop`, `setdefault`, `update`, `copy`, `clear`, `del` and `in` use it. Something put
  in under a key that is not known gives it up, and the dict is a join again.
- **`f(**d)`** passes the keys `d` certainly holds, and may pass those it may hold.
- **A `for` loop over such a dict, or one of its views, runs the body once for each key**, in
  order, with the loop variable that key. A key that may not be there is an iteration that
  may not happen. What it reports in more than one iteration is reported once.
- **`setattr(obj, name, value)` with a name that is known after all** (a parameter given one,
  a key gone through one by one) is `obj.name = value`. With one of a few names, each is the
  one on a path of its own.
- **A metaclass that changes the namespace** before `type.__new__` gives the class what the
  namespace holds. A name it took out (`attrs.pop("Meta")`) is not on the class.
- **`copy.copy` and `copy.deepcopy`** of an object of the project's, or a list, set or dict,
  give a new one holding what the original does (or copies of it). A class that says how it
  is copied, or reads attributes through `__getattr__`, is not followed.
- `str.startswith` and `str.endswith` on strings written out are known.
- The metaclass's `__new__` gets 100,000 statements to make a class, not 10,000: it runs once
  for each class and goes through the class's and its bases' options one by one.

Two bugs came up on the way. A loop over a view of an empty dict ran its body once: the view
was taken for something else. And a loop that did not settle while a function definition was
checked forgets every variable, which then counted as the function changing every variable of
its module. When that function was later run unseen, peewee's `multi_types` was forgotten, and
`Value(0.75, False)` came out as perhaps going through a float. Now such a function changes
only what it declares `global` or `nonlocal`.

The mutant counts are as they were (the 68: 7 caught, 3 as errors). A model whose base is
itself a model is still not followed through: the field names a base passes on reach
`setattr` from a list, one of several, and the primary key a model inherits escapes on the
way to `Field.bind`. The yardsticks report the same as before, in the same time.

### Following a model whose base is a model

Two more rounds, each a fact about types the inherited model's making stopped on:

- **`x is False` and `x is True`** are known, as `x is None` was: an object, number, string,
  class or function is neither. peewee's `if pk is not False:` set the primary key on one path
  only, so the key a base model left was `AutoField | None`, without its name.
- **A loop over a tuple runs its body for each item**, as one over a dict's known keys does
  (`for b in bases`).
- **`isinstance` of a function or method** against a class of the project is `False`.
- **`k in d`, for a dict, compares `k` with the keys only**, not the values. Comparing it with
  every field the namespace held followed each field's `__eq__` and five other operators,
  which made an `Expression` each time: making a model took more than 100,000 statements, and
  now takes under 5,000.
- **A dict with nothing in it holds no key**, and `None` or a number is never one of its
  string keys.
- **`type(name, bases, namespace)`** makes a class of the project's: a subclass of the one
  base, holding what the namespace holds, when the base is made by `type` and the namespace
  refers to no object. Before, it handed the base and namespace to code not followed. peewee
  makes each model's `DoesNotExist` this way.
- **A set of strings written out holds those strings**, and `set(d.keys())` the keys of a dict
  known one by one, up to 64 of them: `"fields" in inheritable` is `False`.
- **`a | b`** in an expression is the union of two sets or dicts, the bits of two numbers, or
  what an object's `__or__` gives. Anything else is not known, and never reported. `|=`
  changes a set in place, which is not modelled.
- **A metaclass of the project's whose only base from outside is `type`** has the values its
  body gives it, other than `type`'s own descriptors (`__name__`, `__doc__` and the like).
- A copy of something not known holds something not known, rather than not being followed.

A base model, made with a subclass after it, now keeps its `_meta`, primary key and database.
The model inheriting from it gets as far as its own fields: `for name, field in fields`
binds each field, so the joined passes of that loop see a field with attributes set on one
path only, which then may have any. Following that loop item by item needs a list's items
known in order, as a dict's keys now are.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before these rounds      | 178 (115) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |
| After                    | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |

The yardsticks report the same as before, in 14 seconds instead of 18.

### Lists item by item

- **A list keeps its items, in order, where they are known**: a list display, `list(t)` of a
  tuple or list, and what `append`, `insert`, `extend`, `pop`, `clear`, `copy`, `reverse`,
  indexing, item assignment, `del`, `+` and `+=` do to it. Two paths that leave it with as
  many items keep each item as either; otherwise only what any item may be is kept.
- **A loop over such a list runs its body for each item**, going through the list by index
  as Python does, so it sees what the body appends. Once its items are no longer known, or
  past 64 of them, the rest of the loop is followed as any loop is.
- A list holding lists keeps only what any item may be: followed item by item, lists of
  lists multiply at each level (`review/slow_layered_calls.py` took 4.5 seconds, from 0.5).
  (No longer: lists of lists are followed item by item too. That program takes 1.3 seconds, from 0.4,
  and no real code measured is slower.)

A model whose base is a model is now made: its `_meta`, database and field accessors are
known, and `Data._meta.nonsense` or a misspelled method on its query is an error. Peewee's
tests make models with more than that, though. A model with a `ManyToManyField` makes its
through model with `type(...)`, under peewee's metaclass, which is not followed yet; so the
68 are where they were.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |
| After                    | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |

The yardsticks report the same as before, in the same time.

### Models made by `type(...)`

A model with a `ManyToManyField` makes a through model when it is bound, with
`type(name, (Model,), attrs)`. Following it needed:

- **`type(name, bases, namespace)`, with a base that a metaclass of the project's makes,** is
  made by that metaclass: its `__new__` is followed with the namespace given, as for a class statement
  (and not its `__init__`, since `type.__call__` runs `type`'s). The namespace may hold
  objects, as a class body's does.
- **A class's `__name__`** is its name, unless something wrote one or its metaclass answers
  for it; **`lower`, `upper` and `strip`** of a string written out are known.
- **A list whose items are known, unpacked** into as many names, gives each name its item
  (`lhs, rhs = self.get_models()`).
- **A class used as a key of a mapping from the standard library** (`model_refs[model]`, a
  `defaultdict`) is only hashed and compared, which `type` does unless the metaclass has its
  own `__hash__` or `__eq__`: it is no longer handed to code not followed.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |
| After                    | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 8 (5)   |

Two of the 68 move: `Context.subquery` renamed is now an error where a test calls it, and a
misspelled `_simple_distinct` set in `__init__` went from a warning to an error. The yardsticks
report the same as before, in 13 seconds.

### Model instances

`Data(key="x")` was not known: making it lost the object twice over, and models made in one
module were lost to the next.

- **A `__dunder__` written on an object is an attribute like any other**, but for `__class__`
  and `__dict__`: Python looks for special methods on the class. peewee's `self.__data__ = {}`
  no longer hands the object to code not followed.
- **Assigning through a data descriptor of the project's runs its `__set__`**, followed, as
  reading one runs its `__get__`: `setattr(self, "key", value)` through a `FieldAccessor`.
- **What the classes of a module were given while its body ran is theirs** for every file that
  imports it: the metaclass making a model gives it its `_meta` for good. Before, every
  attribute the body had not given a class was forgotten at the end of the file, and the class
  with it.
- **An attribute assigned through the name of a class the same function defines**
  (`Meta.primary_key = False` in `playhouse/reflection.py`) is assigned on that class only,
  and no longer makes every class's `primary_key` uncertain.
- **`getattr(Class, name)`, the name not known**, no longer hands on the classes the class
  holds (`accessor_class`): their methods may be called from then on, and that is all. Nor does
  calling one of too many things to follow each hand on the classes among them: what runs is
  their `__new__` and `__init__`.
A model made in peewee's test base (`TestModel`) is now made in any module that imports it,
with its `_meta`, and an object of one is made with what it is given. What peewee's own tests
do next goes through the test database, which `tests/base.py` picks from the environment
(`PEEWEE_TEST_BACKEND`): which class it is cannot be known, and nothing called on it is
followed.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 8 (5)   |
| After                    | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 9 (5)   |

The yardsticks report the same as before, in 13 seconds.
