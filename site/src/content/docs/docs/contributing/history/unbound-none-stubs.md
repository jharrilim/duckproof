---
title: "Unbound names, None, stubs and imports"
description: "Rounds on locals read before they are assigned, values that may be None, the standard library's classes, and imports."
---

## Variables read before they are assigned

`name::unbound` and `name::maybe-unbound`, added for two of the [bugs pyright found](../../../coverage/comparison/#what-pyright-reports-on-code-that-works). Here is what they report on the yardsticks: the four libraries, the Django app, and Django 1.10's own 849 files.

| Project            | Errors | Warnings | Real bugs among them |
| ------------------ | ------ | -------- | -------------------- |
| toolz              | 0      | 0        |                      |
| peewee (repository) | 0     | 2        | 2: `_normalize_join` (the bug pyright found), and `CySqliteDatabase.backup`, which falls through an `if`/`elif` with no `else` for any other kind of destination |
| bottle             | 0      | 1        | 1: `ConfigDict.load_dict` (the bug pyright found) |
| Flask              | 0      | 0        |                      |
| Django app         | 0      | 0        |                      |
| Django 1.10        | 0      | 10       | 0                    |

Django's 10 are of two kinds, which the checker cannot tell apart from the real bugs:
- `if`/`elif` chains with no `else`, where something the code does not show makes sure one branch is taken (a template tag always starts with one of three markers);
- search loops that `break` once they find a value, then use it, where the data makes sure they find one.

pyright reported 27 possibly unbound names on the four libraries, 2 of them real.

Three rules keep the warnings down from 430 on the first run:
- A path out of a `try` part way through, by an exception, is not counted.
- A read under a condition entered after the paths joined is not counted.
- Each way a name may be unbound is kept as its own set of reasons. So a path that is the first time through one loop *and* past another that did not go round counts as the second.

The check costs about 8% on Django (4.2 seconds to 4.5) and 3% on peewee.

## Values that may be `None`

Five of pyright's twelve bugs are `None` reaching something that cannot take it. Each needs
something different:
- bottle's `expires` passes `parse_date(x)` to `datetime.utcfromtimestamp`, and `parse_date`
  returns `None` from its handler. Two things hide it. Where one path gives `None` and another
  gives something not known, the join is `Unknown`, so `parse_date` is said to return `Unknown`.
  And the lambda is inferred where it is defined, 1,000 lines before `parse_date` is bound.
- bottle's reloader passes `None` to `os.path.exists` only if `mkstemp` raises. That is a path
  out of a `try` part way through, which the unbound check does not count either.
- Flask's `mod.__file__` is `str | None` in the stub of `ModuleType`. Instances of the standard
  library's classes are not modelled.
- peewee's two read an attribute of a module bound to `None` when its import fails. Reading an
  attribute of a value that may be `None` is not reported, by choice (see [Checks](../../../coverage/checking/#checks)).

A trial kept `None` in such a join (`Unknown | None`), which is what bottle's bug needs. It
warned on bottle's shape in a small file. On the yardsticks it gave 10 new errors (8 on
Django, 1 on toolz, 1 on Flask) and 2 `type::may-fail` warnings, and none was certainly a bug.
In each, other code rules out the `None`: toolz's `num_pos_args` is given `signature_or_spec` of
one of its table's own lambdas, whose signature is always found, and Django's `change_view` unquotes `object_id` only on the
branch where it was given. One is arguable: Django's SQLite backend passes `parse_datetime` of a
stored value to `is_aware`, which fails if the database holds a malformed date. Pyright fares
the same. Of its errors on the four libraries, 169 are about `None` and 5 of those are real.
Of the 49 that pass a value that may be `None` as an argument, 2 are real. The trial was
reverted: a value that is `None` on one path and not known on another is still `Unknown`.

What was kept is the stubs' parameters, followed through what they are declared as. Most are
declared through aliases and protocols (`FloatInt`, `StrPath`, `SupportsIndex`), so a call
was checked only where a parameter was a plain builtin type. Aliases are now followed, across
stubs and to `builtins`. `None` is known not to fit a class, nor a protocol that asks for
something `None` does not have. `time.sleep(None)`, `os.path.exists(None)`, `json.loads(None)`
and `datetime.fromtimestamp("1")` were missed and are now warnings. Nothing changed on the
yardsticks or in the injected mistakes, and the cost is not measurable.

## Objects of the standard library's classes

Of the 30 misspelled attributes read from a local or parameter in toolz, none was caught by
anything: 12 are read from `inspect.Signature` and `inspect.Parameter` objects, 5 from a
string, list or dict, and 1 from a standard library class (`itertools.chain.from_iterable`).
Peewee's are much the same. So calling a class of the standard library now makes an object of
it, a stub's declared return type gives one, and what it has is read from its stub and those of
the classes it inherits from; a string, number, list, dict, set or tuple is read from the stub
of `builtins`. A name it lacks is a warning where it is read, and where it is handed to a
function that needs it (`type::duck-constraint`), unless a declared type for the parameter
says more. `None` passed there is still an error.

Caught by a warning that nothing caught before: 5 more in toolz (123 of 263, counting errors and
warnings) and 2 more in peewee (100 of 294). The `inspect` ones are still missed: most are read
from what `sig.parameters.values()` gives, which needs generic types, and the rest from a
`sigspec` the function is handed where it is not known.

What it costs on the yardsticks:

- toolz gains a warning: `num_pos_args(signature_or_spec(func))`, where `signature_or_spec`
  returns `None` when `inspect.signature` raises. It is the case the trial above judged not a
  bug: toolz only gives it its own lambdas. It is a warning now because the other path is known
  to be an `inspect.Signature`, and a value that may be `None` with a known type was already
  reported that way.
- rich loses a false warning: `None` declared by a stub (`inspect.getdoc`) was not taken out by
  `if docs is None: return`.
- A value a stub declares is taken on trust, so what is worked out from it is a warning; more
  values are now declared. That turned Ansible's two real `type::arity` errors in `virt.py`
  into warnings, through `self.conn` set after a `subprocess` call. Whether arguments fit the
  parameters now rests only on how the function called was found, and they are errors again.
- A comparison is still taken to give a `bool`, though `__eq__` may make anything (peewee's
  `User.name == "x"` builds a query), so the attributes of a `bool` are checked only on `True`
  and `False`: checking every `bool` gave 16 false warnings in peewee's tests.
- Django takes 5.7 seconds, as before.

## Generic classes of the standard library

Most of the `inspect` misspellings were read from what `sig.parameters.values()` gives. So a
generic class's type variables are now followed: a stub's declared type gives an object with
its type arguments (`MappingProxyType[str, Parameter]`), the bases a class names bind those of
the classes it inherits from (`Mapping[_KT_co, _VT_co]`, `Collection[_VT_co]`), and what a
method or property declares is read with them. Looping over an object of a stub class, or
`list()` of one, gives what its `__iter__` declares; indexing one, what its `__getitem__`
declares. Annotations written with a module (`types.MappingProxyType[...]`) are now read.

It caught one more in toolz (124 of 263) and none in peewee (100 of 294). The rest of toolz's
are read through a slice, `params[skip:]`, which is `Unknown` for any list, or from a `sigspec`
the function is handed. What it took to keep the yardsticks quiet:

- A stub that declares a base class means any subclass: `ast.walk` gives `ast.AST`, whose
  `lineno` flask's upgrade script reads. An object a stub declares to be of a class its own
  module has subclasses of is not said to lack anything, until `isinstance` (now followed for
  stub classes, and for `module.Class`) narrows it.
- Two objects of different stub classes in a union were merged into the first, since the
  objects of the previous change: `Comment | DocumentType | Element | ProcessingInstruction`
  showed as `Comment`. So were two functions of the standard library.
- Django's `first_node` loops over `childNodes` and returns a node that is not a comment. That
  one of the four classes lacks `tagName` is not reported where the node is handed on: a union
  a stub declares is reported only when each of its classes lacks the name. Its `None`, when
  the loop finds nothing, is reported, as a warning: Django gains two.
- An element of a tuple a stub declares, unpacked (`for name, p in ....items()`), kept the
  type without the mark of resting on the stub, so `name + 1` was an error. It is a warning.
- Overloads that differ only in their type arguments (`re.match` gives `Match[str]` or
  `Match[bytes]`) agree on the class.
- Django takes 5.6 seconds.

## Modules missing in the target version

`import::missing-module`, added for bottle's `import cgi`. On the yardsticks, with the default
target of Python 3.15:

| Project            | Warnings | Real bugs among them |
| ------------------ | -------- | -------------------- |
| bottle             | 1        | 1: `import cgi` at the top of `bottle.py` (the bug pyright found) |
| Django 1.10        | 3        | 3: `import cgi` in `core/handlers/wsgi.py`, `core/management/templates.py` and `http/multipartparser.py`, so Django 1.10 cannot be imported on 3.13 |
| the others         | 0        |                      |

Four imports of removed modules are left alone, rightly: bottle's two `from imp import
new_module` are under a test of the version and in the Python 2 branch, Flask's tests import
`imp` in a `try` that catches `ImportError`, and Django's `import imp` is in the `else` of `if six.PY3:`. bottle's plugins import `distutils` in their `setup.py`, which works where
setuptools is installed, as it is wherever `setup.py` is run. The check costs nothing
measurable.

## Circular imports

`import::circular`. On the unchanged yardsticks it reports nothing, rightly: each is imported
by its users without failing. To measure what it catches, cycles were seeded into copies: for a
module A whose top level does `from <pkg>.B import X`, `from <pkg>.A import Y` was added at the
top of B, Y a function or class A defines, and Python imported A first and B first, each in a
fresh interpreter.

| Package | Seeded | Python fails on a circular import | duckproof reports | Missed |
| ------- | ------ | --------------------------------- | --------------- | ------ |
| rich    | 40     | 38 (2 more stop first at a missing package: `pygments`, `markdown_it`) | 40, all errors | 0 |
| toolz   | 22     | 20 (2 more stop first at a missing `pytest`) | 22, all errors | 0 |
| Flask 0.12 | 34   | not known: `werkzeug` is not installed | 29, all errors | 5 |

The four that Python could not confirm are cycles by construction, failing as reported once
the missing package is there. Flask's five misses are all seeded into `_compat.py`, which calls
`exec`, so what it binds is not all known; until a first version of the check stopped taking a
read of `sys.modules` (`sys.modules['__main__']` in `app.py`) to mean the same, it reported 10.
The check costs nothing measurable (Django about 4.5s, as before).
