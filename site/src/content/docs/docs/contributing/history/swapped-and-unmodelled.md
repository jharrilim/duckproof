---
title: "Swapped arguments and unmodelled statements"
description: "Rounds on swapped arguments, nested unpacking, asserts, chained assignments and a loop's else."
---

## Swapped arguments

The largest group of mistakes no tool reported: a swapped argument rarely fails in the function
it is passed to, and nothing declares which order is right. But untyped code often names its
values after the parameters they are for, so a call is reported when two of its positional
arguments are each named after the parameter the other is passed as: `has_keywords(sigspec,
func)` for `def has_keywords(func, sigspec)`. An argument counts as named when it is a name or
an attribute (`self.sigspec`). It is a warning, `type::swapped-arguments`: a likely mistake,
not a proven one.

| Swapped arguments injected      | toolz    | peewee   | bottle   | Flask    |
| ------------------------------- | -------- | -------- | -------- | -------- |
| Reported before                 | 2 of 30  | 0 of 30  | 0 of 30  | 2 of 26  |
| Reported by the new warning     | 15       | 13       | 6        | 7        |
| All mistakes, error or warning  | 124 to 139 of 263 | 100 to 113 of 294 | 104 to 110 of 272 | 101 to 108 of 270 |

On the eight yardsticks unchanged it reports nothing, and Django takes 5.6 seconds as before.
What it took:

- A pair that names two ends of one relation is often passed either way on purpose, to undo or
  for the mirror image: `rename(new_model, old_model)` for `def rename(old_model, new_model)`.
  Two names that differ in one word only, where those words are opposites (`old` and `new`,
  `src` and `dst`, `left` and `right`, `a` and `b`, 33 pairs), are left alone. That costs one
  of peewee's: `_normalize_join(dest, src, ...)`.
- Most of the calls are through `self`, to a method of the class being defined, which is not
  known yet while its body is read; and many are of a function the module defines further on.
  These are checked once every class and module is known, against the method as the class (or
  the first base that has it) defines it, whatever replaces it later: bottle's `Bottle` is
  replaced, and its calls were missed until then. A method with a decorator is not taken to
  have its object as `self`; a `classmethod` or `staticmethod` called through `self` is
  checked.
- `self` remembers a method it is asked for, so the second call of `self.add_header` in a
  function, or one in a loop or a comprehension, read a method that was no longer `Unknown`,
  and was not looked at: bottle and peewee each lost one, Flask one.

One predicted is still missed: Flask's `explain_template_loading_attempts`, imported inside the
method from `debughelpers`, which imports `flask.app` and is still being imported when the
method is read. What is left of the swapped arguments is mostly values not named after anything
(`touni(source, 'latin1')`, `start_response(response._status_line, ...)`).

## Nested unpacking

Most of the `None` passed where it is used that no tool reports cannot be proven at the call
(toolz's `getter(None)` returns a function that fails later, `take(None, seq)` is
`islice(seq, None)`, which is allowed). But some can, and were missed for a reason that had
nothing to do with them: peewee's `self._path(None)` loops over `keys`, and was not checked
because its requirements were dropped as resting on a class changed since, `Node`. Nothing had
changed `Node`: one `for i, (name, keys, ...) in enumerate(plan):`, a nested target, was not
modelled, and a statement that is not modelled hands everything it reads, the class it tests
with `isinstance` included, to code that is not followed. From then on `Node` was open, and so
was everything that built a node. Flask had the same in `debughelpers.py`, which tests
`isinstance(..., Blueprint)`: every call through `self` in a `Blueprint` went unchecked.

A nested target is now unpacked through a temporary (`for i, t in ...` with `name, keys = t`
first in the body; for a comprehension, a clause over `[t]`). The yardsticks have 53 such loops,
8 assignments and 5 comprehension clauses: peewee 25, Django 22, rich 13, Ansible 3, Flask 2
and toolz 1.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 139 of 263 (89 errors) | 113 of 294 (67) | 110 of 272 (38) | 108 of 270 (50) |
| After                             | 139 (89) | 123 (77) | 110 (38) | 138 (79) |

Of the 40, 39 are errors at the mistake, wrong calls through `self` (`self.record_once()`
without its function, `self._path(None)`) in classes no longer open, and one a warning in the
loop now checked (`info.apend`, on a list). On the yardsticks it found one hazard,
peewee's `examples/graph.py` (see [Known hazards](../../../coverage/hazards/#found-while-measuring)), and once that was fixed it changes nothing:
the same 285 findings, and Django takes 5.5 seconds.

Calls through `self` were also not checked when the method's name was assigned on any object
anywhere: peewee's `Table` sets `self._path`, which hid every call of the JSON helpers' `_path`
method. Only an assignment that may reach the object counts now (see [Known hazards](../../../coverage/hazards/#found-by-the-fourth-review), fourth
review, row 3); that alone caught one more in peewee. Before the loop was found, keeping the
requirements a changed class does not touch was tried (`keys` must be iterable whatever `Node`
is): 3 more in peewee, nothing elsewhere. It is not done: once a class changes, all of a body's
requirements are dropped, since which paths it takes may rest on the class too.

## Asserts, chained assignments and loop `else`

The statements left unmodelled most often on the yardsticks were `assert` (3,224, almost all in
tests), `a = b = v` (118) and a loop with an `else` (42). Each handed what it read to code that
is not followed, classes included. toolz's tests read `curry` inside `assert`s
(`assert curry(h)(0.0) == 0`), which left every read through `self` in `curry` unchecked.

`assert test, msg` is now `if test: pass` with `else: raise msg`, so what follows sees the test
hold. `a = b = v` assigns `v` to a temporary, then the temporary to each target. A loop's `else`
runs on the paths that leave the loop without `break`, and the paths that break out join after
it.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 139 of 263 (89 errors) | 123 of 294 (77) | 110 of 272 (38) | 138 of 270 (79) |
| After                             | 155 (94) | 124 (78) | 110 (38) | 138 (79) |

None is lost. In toolz, 9 are misspelled reads through `self` in `curry` and 2 are methods of
`curry` renamed where defined, now warned of. Five more are errors at wrong calls in
`itertoolz.py` (`getter(key)` without its argument), 2 of which were warnings before. peewee's
one is `intersect = __and__ = __compound_select__('INTERSECT')` with its argument dropped.

On the yardsticks it found three hazards, rows 2 to 4 of [Found while measuring](../../../coverage/hazards/#found-while-measuring) under Known
hazards. All were in code that was already modelled, but the newly modelled statements made them
show. Once they were fixed, the findings went from 285 to 281:

- Five Ansible warnings are gone. Four were a name read under a later `if`, inside a call
  nested in another call. The fifth is a duplicate: `rpm_key.py`'s `main()` was warned of as
  failing on its `self.json_fail` bug, which is still reported where it is written and at the
  call in `main`. Whether that duplicate is reported depends on which other files are checked
  with it, before this change as well.
- rich has one new warning, at a test now that its `assert` is modelled. It passes
  `1500000.0` where `size` is declared `int`.

Django still takes 5.9 seconds.
