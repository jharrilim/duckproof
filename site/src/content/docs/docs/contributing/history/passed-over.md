---
title: "Mistakes the checker passed over"
description: "Rounds on the wrong calls, misspelled attributes and renamed functions the checker missed, and checking with the tests."
---

## Wrong calls the checker passed over

Of the injected wrong-argument mistakes (a required argument dropped, one too many, a keyword
misspelled), 71 were missed by the last version. Sorted by why, the three biggest causes were:

- A call to a function defined further down the module, or a function calling itself. The name
  is not bound yet where the body is inferred. Such a call is now checked once the module has
  run, against what the name holds then, unless something rebinds it or a `try` around it
  catches `TypeError`. 13 more.
- `exec` or `eval` anywhere in the module made everything it held unknown, even with a namespace
  of its own: bottle's `exec(code, env)` in its template engine. Now only no namespace, or one
  that may be the module's (`globals()`, `vars()`, a `__dict__`), does that. 10 more, in bottle.
- A class whose name is read by a function passed to code that is not followed (a decorator from
  a library, say) was taken to be changed by that code when its statement ran. It may make an
  object and call its methods, which does not change the class: now those methods are taken to
  run at any time, and the class stays known. 10 more.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 155 of 263 (94 errors) | 124 of 294 (78) | 110 of 272 (38) | 138 of 270 (79) |
| After                             | 169 (112) | 135 (87) | 133 (59) | 141 (81) |

None is lost. Of the 51 more, 38 are wrong-argument calls; most of the rest are misspelled
attributes, and 2 are `None` passed where it fails. In toolz, 5 warnings became errors.
The 33 wrong-argument calls still missed are mostly in nested closures (a decorator's inner
function calling `self.method`), methods of a class with a metaclass (peewee's `Model`),
decorated methods, and classes replaced by code that is not followed.

The class-binding fix brought 7 false warnings to peewee's tests, from two hazards that the
class being unknown had hidden: rows 5 and 6 of [Found while measuring](../../../coverage/hazards/#found-while-measuring). Both are fixed, and the
yardsticks stay at 281 findings. Loops that define functions now settle instead of running out of
passes, so Django takes 3.7 seconds, down from 5.7, and Ansible 11.5, down from 12.9.

The next cause was a call through `self` in a function or lambda nested in the method: a
decorator's inner function (`def decorator(f): self.add_app_template_test(f, name=name)`), a
callback (`lambda s: ...` passed to `self.record_once`, itself called wrongly), a thread's
target. `self` there is the method's, and such a call is now checked as one in the method is, as
long as the nested function does not bind `self` itself and the method never binds it to
something else. So is a call through another name for `self` (`me = self`). And bottle's
`functools.wraps(getattr(Bottle, name))` handed `Bottle` to code that is not followed, which
took the class to be changed: every call through `self` in it went unchecked. Reading an
attribute of a class by a name not written out no longer does: what it reads may be used
anywhere, so the class's methods may run at any time, but the class is not changed.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 135 of 294 (87) | 133 of 272 (59) | 141 of 270 (81) |
| After                             | 169 (112) | 137 (89) | 136 (62) | 149 (89) |

All 13 are errors, and none is lost; two are `None` passed where a method of Flask's
`Blueprint` cannot take it. The yardsticks stay at 281. Of the 71 wrong-argument calls first
missed, 24 still are: methods of a class with a metaclass (peewee's `Model`), a decorated
method, an `__init__` that subclasses call through the class (so its `self` may be anything),
calls inside a `del`, and a few that are not mistakes (`func` is a parameter).

Duck constraints now follow another name for a parameter (`q = p; q.x` requires `x` of `p`). It
changes none of the injected mistakes, which never go through a renamed parameter, and none of
the yardsticks' findings.

Of the 120 mutants that pass `None` for a call's first argument, 76 were missed. Sorted by why,
most are not mistakes at the call: the function accepts `None` (`take(None, seq)`, bottle's
`tob(None)` gives `b''`), only stores it for later (peewee's `Asc(None)`, `CommaNodeList(None)`),
or fails inside the standard library (`os.path.join`, `datetime.fromtimestamp`). Of those that
fail at once, two causes were the checker's:

- A call to a function defined further down the module was checked for the number of arguments
  but not for what they are: `total_seconds(None)` in a method of Flask, `html_escape(None)` in
  bottle's error handler. Such a call now keeps what each argument is where the value is known
  (`None`, a number, a string), and that is checked against what the function requires once the
  module has run.
- `in` was not modelled, so `if '(' not in p` required nothing of `p`, and `'(' in None` was not
  reported. Now the right side must be something `in` can look through (`__contains__`, or
  iterable), a string looks only for strings, and a class's own `__contains__` is called.

A call through `self` checked this way had reported, as an error, a requirement that rests only
on a stub: Flask's `self.record_once(None)` hands `None` to `functools.update_wrapper`, which
typeshed declares to take a callable but which accepts `None` at run time. It is now a warning,
as the same call is when checked where it is made.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 137 of 294 (89) | 136 of 272 (62) | 149 of 270 (89) |
| After                             | 169 (112) | 137 (89) | 138 (64) | 150 (78) |

Three more are caught, all errors: bottle's `_re_flatten(None)` and `html_escape(None)`, and
Flask's `total_seconds(None)`. The 11 fewer errors in Flask are the `record_once` calls, now
warnings. The yardsticks stay at 281. What is left among the missed `None` mutants that fail at
once is mostly calls through `self` in classes the checker cannot follow (peewee's `ModelSelect`,
whose bases are changed by code it does not see) and an `assert p is not None`.

Why `ModelSelect`'s bases were taken to be changed: `_HashableSource.__init__` calls
`super(_HashableSource, self).__init__(*args, **kwargs)`. A call with `*` or `**` arguments is not
modelled, so every name it reads was taken to be handed to code that is not followed, the class
named in `super(...)` included. Being handed on, the class may have been changed, so every
attribute of it, and of every class inheriting from it, read as unknown: `__getattribute__`
included, which made each of them look like a class that answers attribute reads itself. Calls
through `self` in all of peewee's query classes went unchecked, and in `AutoField`, which does the
same. The class in `super(C, self)` only says where to start looking for the method, and is no
longer taken to be handed on. Of peewee's 349 calls through `self`, 12 are now left unchecked, down
from 25; 7 of them are in `Model`, which has a metaclass.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 137 of 294 (89) | 138 of 272 (64) | 150 of 270 (78) |
| After                             | 169 (112) | 142 (94) | 138 (64) | 150 (78) |

All 5 are errors, in peewee's query classes: one argument too many (`apply_alias`, `_convert_dq`,
`_get_model`), a misspelled keyword (`_member_sql`), and `None` passed where it fails
(`convert_dict_to_node`). The yardsticks stay at 281.

Calls through `self` in a class a metaclass makes are now checked as warnings. The metaclass may
put something else in the method's place, which cannot be ruled out: peewee's `ModelBase` writes
class attributes under names it computes, through `attrs[k] = ...` and a field's `setattr`. But a
metaclass replacing a method the class body defines is unusual, so a call that method does not
take is likely a mistake. Not when the metaclass's own code writes the method's name as a string
(`namespace["render"] = ...`, row 4 of the [fourth review](../../../coverage/hazards/#found-by-the-fourth-review)), nor when the class also has `__new__`
or bases that are not listed. Peewee gains 2 warnings, both in `Model` (`self._pk_expr(None)` and
a misspelled keyword to `self.dependencies`); nothing else changes, and the yardsticks stay at 281.

## Misspelled attributes the checker passed over

The misspelled attributes the checker missed most were reads through `self` (24 of 30 in peewee)
and attributes `__init__` sets (25 of 30 in peewee, 15 of 20 in toolz), where the class is
known. Of the 131 such mutants missed in the four projects, 46 were in classes the unset-attribute
check left alone only as meant to be completed by subclasses, because some class they were
related to had a method that raised `NotImplementedError`. In peewee that was nearly every class, through
`Node.__sql__`; in bottle, every template class through `BaseTemplate.prepare`; in Flask,
`SecureCookieSessionInterface` through `SessionInterface.open_session`. But those classes write
the method themselves, so an object of one is complete as it is. Now a class is left alone only
when an object of it, or of a subclass in the project, finds such a method through its MRO, and
not when that method replaces one a base writes, which says the class does not support it
(peewee's `Insert.where`).

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 144 of 294 (94) | 138 of 272 (64) | 150 of 270 (78) |
| After                             | 169 (112) | 166 (94) | 145 (64) | 155 (78) |

None is lost, and all 34 are warnings: 32 of those 46, and two methods renamed where they are
defined in Flask, found where `self` reads them. The yardsticks stay at 281: no class the change brings into the
check reads an attribute nothing sets.

Of the misses left, 31 are in classes that are checked: an attribute set on two paths of
`__init__` with only one misspelled (toolz's `curry._partial`), one every object has anyway
(`__doc__`, `__name__`), or one nothing reads through `self`. Most of the rest are in classes
with a base outside the project (Flask's `Request`, from werkzeug), or with `__getattr__`.

## Renamed functions the checker passed over

Of the 75 functions renamed where they are defined that went uncaught, 33 break nothing in the
project: nothing calls them (13), they override a method the base still has (11), their class
is built on one from outside (6), or they are only named in strings or are a property's setter.
Of the rest, 14 were read by their bare name, which should have been an undefined name or an
import of a name the module does not define. Neither was reported, for one reason: the checks
were off. One `exec` or `eval` anywhere in a file, or one read of `sys.modules`, turned off
undefined names in the whole file: in bottle, both, so nothing read that nothing binds was ever
reported there. And one read of `sys.modules` anywhere in the project turned off imports of
names a project module does not define, in every file: Flask's `cli.py` reads
`sys.modules[module]`.

Now `exec` and `eval` turn the check off only without a namespace of their own (bottle runs
templates with `eval(code, env)`), and not on a path only Python 2 takes, when checking for
Python 3 (bottle's `eval(compile('def _raise...'))`). Reaching into `sys.modules` makes them
warnings: a module can be given names through it, but rarely is. `sys.modules[__name__]`, a
module reaching itself, still turns the check off. An import hook can make up a submodule of
any package (Flask's `flask.ext` finds `flask.ext.foo` as `flask_foo`), so with a file that
reaches `sys.meta_path` or `sys.path_hooks`, an import from a package of the project is not
reported.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 166 of 294 (94) | 145 of 272 (64) | 155 of 270 (78) |
| After                             | 169 (112) | 166 (94) | 152 (64) | 162 (78) |

None is lost, and all 14 are warnings, since both projects reach into `sys.modules`. Two in
Flask are functions nothing calls but `flask/__init__.py` imports (`render_template_string`,
`get_template_attribute`). The yardsticks stay at 281. Without the import hook rule, Flask's
gained 5 warnings: 4 imports from `flask.ext`, which its hook provides, and one real
`from flask import Module` in a test application, which this Flask no longer has. The rule
silences that one too.

## Checked with the tests beside it

The mutants above are checked with the changed file alone. A project is checked whole in real
use, its tests included, and peewee checked that way caught fewer: 138 of 294, against 166 with
`peewee.py` alone. Two causes, both in how a class handed to code that is not followed was
treated:

- A test handing a class to such code (`loader(SqliteQueueDatabase)`, or
  `MySQLDatabase.__new__(MySQLDatabase)`) took it to be replaced: every attribute of it and of
  every class it inherits from read as unknown, and every call through `self` in `Database` went
  unchecked. Now such a class is only handed on. What its methods are is still taken as written
  in the class, and a call through `self` that they do not take is a warning that says the class
  was handed on. A class made by `type(name, bases, namespace)` still has its bases taken to be
  replaced, since the namespace may put anything in them.
- A class made after one of its bases was handed on looked up `__getattribute__` and `__new__`
  through that base, found them unknown, and so was taken to answer attribute reads itself and
  to be made in a way that is not known. Each class in the family hid the calls of every other.
  peewee's tests define `ReconnectMySQLDatabase(ReconnectMixin, MySQLDatabase)` after another
  test hands `MySQLDatabase` on. Hooks are now looked up as written.

| peewee mutants caught, error or warning | `peewee.py` alone | With the tests |
| --------------------------------------- | ----------------- | -------------- |
| Before                                  | 166 of 294 (94 errors) | 138 |
| After                                   | 166 (94)          | 162 (66)       |

None is lost either way, and the yardsticks stay at 281. With the tests, 26 of the file-alone
errors are warnings, in classes the tests hand on (`Database`'s `self._log_query(sql)`, for
one). 5 mutants are still caught only with the file alone.
