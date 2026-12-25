# What was tried to close the gaps

Every piece of work on what the checker misses, by `/loop /close-gaps` or by hand, newest last. What
was dropped, or looked at and ruled out, is written down too, with why: it is not tried, sorted or
suggested again the same way. "Already settled" comes first: read it before choosing what to do.

Each run starts with a heading of its own and the commit it began at:

    ## Run N, YYYY-MM-DD, from `COMMIT`

and each round is one entry under it:

    ### Round N: the rule (kept | dropped)
    - Rule: what Python does, and where the reference says so
    - Change: what the checker does now
    - Caught: toolz A -> B, peewee C -> D, boltons (held out) E -> F
    - Real bugs found in working code, or why it was dropped
    - Left: what of this rule is still not caught, and why

## Already settled

As of `c17b411`, 2026-12-25: 160 planted mistakes missed in toolz (69) and peewee (91).

| Missed | Count | Sorted | What is left to do |
|---|---|---|---|
| First two arguments swapped | 46 | run 1 round 1, run 2 round 1 | Most hand on what only the caller knows, or give a wrong answer and raise nothing, which is no error here. No verdict for each was kept |
| `None` for the first argument | 28 | run 2 rounds 1 and 5 | As above |
| Attribute read misspelled | 39 | one by one, 2026-12-24 | 7 provable, listed below. 5 are caught by a `try`, 2 rest on stubs only, 11 are on objects that may be given any name, 14 only the caller knows |
| Attribute misspelled where `__init__` sets it | 21 | 2026-12-23 | About 12 depend on which method runs first; most others are names set on objects not known, or from `**kwargs` |
| Function renamed where it is defined | 20 | one by one, 2026-12-24 | None provable: a parent has the name (6), nothing calls it (6), object not known (3), some classes only (2), `Model.save` (1), toolz's `key` in `memoize`, for some callers only (2) |
| The rest | 6 | no | |

The 7 provable reads: `sqlite3` in peewee, chosen between an optional package and the standard one (3);
`OP.EQ` in peewee, forgotten at a call not followed (1); in toolz an attribute of a `dict` subclass, a
method of `obj.__dict__`, and an error made a warning by an unrelated argument that came from a stub (1
each).

Do not do again:

- **Sort these groups.** Only the swapped and `None` arguments have no verdict for each, and they were
  read twice. `tail(1, seq)` swapped was named in run 2 round 1: its handler has to be known to run.
- **Learn the types of parameters from the calls in the project.** Counted 2026-12-24, not built: a call
  whose arguments are known is followed already, and in the rest the call does not say either.
- **Give calls a larger allowance to catch more.** Ten times as much changed 4 of peewee's 97 misses, two
  for the better and two for the worse.
- **peewee's third `save()`.** Tried three ways, below.
- **`setattr(obj, name, value)` weakening what `obj` holds.** The rule is right, but only 3 of the misses
  carry that warning. A draft of 25 lines was not kept.
- **peewee's `Metadata` and `Model.save`.** Attributes are set from `**kwargs`: any name may be given.

What the scores say: from the end of run 2 to here, toolz went from 174 to 180, peewee from 141 to 147,
and boltons, held out, stayed at 105 through every piece. More rules picked from what toolz and peewee
miss are not likely to help other code.

What only duckproof reports, measured 2026-12-25: in released code almost nothing. pyright gives an error on the
same line for 170 of its 194 errors in three sets of 44 packages, and two of the rest are bugs no other tool
reports. Of the 487 planted mistakes, 24 are its alone: `None` (14), swapped (4), a callback's arguments (2), others (4).
The docs now call it a bug finder with a short list; see `what-it-finds.md`. More rules for kinds pyright
already reports do not add to either.

## Run 1, 2026-12-23, from `bbdb640`

### Round 1: a method runs on an object that was made (kept)
- Rule: `self.x` is looked up in the object, its class and those it inherits from (3.3.2). That
  another class of the family is unfinished (`NotImplementedError`) or a mixin says nothing of an
  object whose own class is complete.
- Change: `type::unset-attribute` judged a family only if every class of it was seen whole. Now a
  method is judged if some complete class of the project finds it. Where another class of the family
  may give any name (`__getattr__`), it is a warning.
- Caught: toolz 169 -> 169, peewee 135 -> 137, boltons (held out) 99 -> 99
- Working code: nothing newly said.
- Left: `SqliteDatabase`, which leaves `sequence_exists` raising `NotImplementedError` because it does
  not support it, still counts as unfinished (2 mistakes). `Metadata` sets attributes from `**kwargs`
  under any name, a real doubt (6). An attribute `__init__` no longer sets, but another method does,
  needs to know which ran first (about 8).
- For next time: a third of what is missed is swapped or `None` arguments, where the callee fails on
  some path only; about 20 of the swapped ones already get the `type::swapped-arguments` warning.

### Round 2: what a decorator gives back is what is called (kept)
- Rule: a decorator is called with the function, and the name holds what it gives back (8.7). Where
  that calls the method with its own first argument, or is a property that does (3.3.2.2), the body
  has the object first.
- Change: `type::unset-attribute`, and calls through `self`, passed over every method with a decorator
  but the plain properties. Now they are judged where the decorator is seen to hand the object on
  (`infer/decorators.rs`). Not where it catches the error, hands on something else, or sets attributes
  under names worked out.
- Caught: toolz 169 -> 171, peewee 137 -> 139, boltons (held out) 99 -> 99
- Working code: nothing newly said.
- Left: a decorator that calls the method with a copy of the object (`clone = self.clone()`), and one
  written as an attribute of a class (`@Node.copy`). Objects of a `property` subclass are still read as
  `Unknown` where the read itself is followed.

### Stopped after round 2
Toolz and peewee together went up in both rounds (304 -> 310) and boltons in neither. Each rule is a
general one, but each reached few mistakes, and none of those held out.

Decided by the user after run 1: swapped arguments are an error only where the call is proven to fail.
What only the names suggest stays the `type::swapped-arguments` warning.

## Run 2, 2026-12-24, from `7aea30b`

### Round 1: what has no iterator cannot be gone through (kept)
- Rule: going through an object asks it for an iterator, and one with none raises `TypeError` (3.3.7).
- Change: an error only in loops and some builtins until now. Also in unpacking, `sum`, `any`, `all`,
  `extend`, the methods of sets, and the functions of the library that ask for the iterator as they
  are called (`GO_THROUGH_NOW`, asked of CPython 3.8 to 3.14), which only a stub was held against. A
  slice of what is not subscriptable is an error as an index of it is.
- Caught: toolz 171 -> 173, peewee 139 -> 139, boltons (held out) 99 -> 100
- Working code: nothing newly said in the end. The gate caught two mistakes on the way:
  `super().__repr__()` reaching `object` was taken to give `None` (tornado), and `islice`, `tee`,
  `deque` and `combinations` look at their count first, so may raise `ValueError` instead.
- Left: of the 77 swapped or `None` arguments missed at the start of the round, most hand on what the
  caller was given and nothing is known of, or give a wrong answer and raise nothing.
- For next time: a generator made and gone through in the same body (`_merge_sorted_binary`); a `try`
  whose body certainly raises, so that its handler certainly runs (`tail(1, seq)` swapped).

### Round 2: a generator runs where it is gone through (kept, caught nothing planted)
- Rule: a generator's body runs as it is gone through (6.2.9.1). Where that is where it is made, and
  to the end, what it requires fails there.
- Change: `list(f(None))`, a loop nothing leaves, comprehensions, unpacking, `*`, `yield from`: an error,
  where it was a warning that the body "does not run until then".
- Caught: toolz 173 -> 173, peewee 139 -> 139, boltons (held out) 100 -> 100
- Working code: nothing newly said.
- Left: a generator held in a name and gone through further on (toolz's `_merge_sorted_binary`), and
  one that fails before its first `yield`, which `next` or a loop with a `break` reaches too.
- Looked at and left: what `inspect.signature` gives, read through a helper that may give something
  else (7, toolz): the failure is on some path only. `OP.X`, a constant made from a dict subclass (3,
  peewee): it is exported and handed to a function, which a module-level table may not be.
  `Metadata`, which sets attributes from `**kwargs` (6): any name may be given.

### Round 3: what a method reads before it sets it, it does not set (kept)
- Rule: an attribute no class gives raises where it is read (3.3.2), and `x.a += 1` reads first (7.2.1).
  So a method that on every path reads a name before setting it never sets it on an object without one.
- Change: such a method no longer counts as setting it; `self.a += 1` is a read; a key looked up
  (`options.pop("a", None)`) is no reason to think an object is given the name.
- Caught: toolz 173 -> 173, peewee 139 -> 140, boltons (held out) 100 -> 102
- Working code: nothing newly said.
- Left: a name written only in a comparison (`k not in ("_partial", "_sigspec")`, 1, toolz) stays a
  reason for doubt: three working programs (`name_only_compared_with_where_it_is_set`) set names so.

### Round 4: a class that is finished but for what it does not support (kept)
- Rule: a class with a method that raises `NotImplementedError` can be made and used like any; what its
  objects lack raises where it is read (3.3.2).
- Change: such a method no longer makes a class one to be completed, where the class writes others the
  same base left and none of its methods calls this one on `self`.
- Caught: toolz 173 -> 173, peewee 140 -> 141, boltons (held out) 102 -> 102
- Working code: nothing newly said.
- Dropped: judging each class that has a method by itself (2 more in peewee). It is true that the method
  fails on an object of one that lacks the name, but it may be meant for the others only, and nothing
  calls it there: docutils' `Parser.parseending`, yaml's `check_state_key`, and the working program
  `answers_names_in_a_subclass`. Whether that is an error is the user's to say.

### Round 5: `None` given to a library function that always refuses it (kept)
- Rule: many functions of the standard library raise `TypeError` for `None` whatever else they are given.
  No annotation proves it (8.7); running them does.
- Change: `refuses_none.txt`, some 220 calls (`int(None)`, `re.match("a", None)`), each an error and each
  run by Python in the tests; not where the project puts something else under the name.
- Caught: toolz 173 -> 174, peewee 141 -> 141, boltons (held out) 102 -> 105
- Working code: nothing newly said.
- The gate failed it once, rightly: a refusal only a stub vouches for ended the path all the same, which hid
  an error after it; and a handler for `AttributeError` was taken to catch it.
- Left: a function that is one of two by the version of Python (`utcfromtimestamp`, 1, peewee).

Run 2 stopped: five rounds done. toolz 171 -> 174, peewee 139 -> 141, boltons (held out) 99 -> 105.
For the user to say: whether a method that fails on objects of some of the classes that have it, where
nothing calls it on one, is an error (round 4).
Answered 2026-12-24: it is not. Only what would crash an actual program is reported (`CLAUDE.md`).

## By hand, 2026-12-23, before run 1

Written down 2026-12-25 from the reports of the time. The count is of the 487 mistakes in
`contributing/comparison.md`: 198 before, 304 after.

- An attribute no class sets is an error, though nothing calls the method (`type::unset-attribute`):
  198 -> 233. The first version was wrong about `email`, which makes classes as it runs.
- Handing an object to a library is no reason to think it is given a name: 233 -> 244.
- What CPython really has, recorded, beside the stubs: 244 -> 282.
- `__slots__`, library bases, `type(...)` and `hasattr` are no reason for doubt by themselves: 282 -> 296.
- Attributes of other objects, after `isinstance` or made in the function: 296 -> 304. Dropped: going by
  the class the caller established, which was wrong about the library's `minidom`; and errors from
  annotations, since babel has a wrong one.
- Dropped: a mask to make giving up on objects cheaper (`contributing/performance.md`).

## By hand, 2026-12-24 to 25, after run 2

Written down 2026-12-25 from the commits and the reports of the time. Scores are toolz / peewee /
boltons, and 174 / 141 / 105 at the start.

### An ordinary peewee program, followed further (kept, caught nothing planted)
- `345d556`, `9e130ff`, `75b8782`, `f13df3d`, `d12e658`, `a29982e`, `fde4ef2`: truth of objects, members of
  sets, iterators asked once, slices with bounds, repeated tests against `None`, `**` of a mapping not
  known, assignment to slices.
- 174 / 141 / 105 after each. peewee's 97 misses, replayed with its own tests after the first, gave
  nothing new either. What it gave: creating, loading and saving twice are followed, several false
  errors are gone, and nltk's missing `highlight` was found.
- Its own mistakes: `list.sort` ignored `key=` and `reverse=` and `__iter__` was called twice, both from
  `345d556` and mended in the next two.
- Dropped: keeping five docutils findings as errors, which gave false ones elsewhere.
- Dropped: the third `save()`. The key the database gives is not known, so the query may be handed to
  code not seen. (1) Its type from the stubs of `sqlite3`: the second save got worse. (2) Taking what may
  be a `Node` for one of the classes seen: all 48 `__sql__` followed, still lost, as they hand the query to
  things read off that object. (3) Guessing the method by its name: not tried, it would say untrue things.

### Certain crashes of builtins and collections (kept, caught nothing planted)
- `db2d509`, `2b2c449`, `405e3a3`, `3f396ed`, `e73143d`: unpacking the wrong number, taking what is not
  there, values a builtin refuses, lists in lists, `frozenset` apart from `set`.
- Chosen from 20 one-line programs written for the purpose, not from code: 174 / 141 / 105 after each. In
  the 80 libraries, one new error, a real one (`min` of nothing in nltk).
- Left out: `next()` of what is empty, as `StopIteration` is often how a loop ends.
- Left: `{[]: 1}`, `max(1, "a")`, `bytes`, `complex`, `math.sqrt(-1)`; what a copied list holds once an item of
  the first is replaced; seven warnings in networkx that are noise.

### Globals bound more than once, and what `isinstance` found handed on (`40c6136`, kept)
- 179 / 141 / 105. The five are reads of what `inspect.signature` gives, which run 2 round 2 had left.

### Tables nothing changes, however made (`ba12db6`, `6bb5660`, kept)
- 179 / 143 / 105: small for its size. Three expected, two caught; `OP.EQ` is still missed.
- The gate failed it once: reading `OP.X` runs `__getattr__`, which used up the allowance of the call
  around it, and four errors became warnings. A read of such a table is now free.

### Four renames (`68bad9c`, kept)
- 179 / 146 / 105. A property with no setter, a class the project makes objects of, `cls(...)`, `__slots__`.
- `Model.save` was called provable and is not: `Model.__init__` sets any keyword.
- Dropped: reporting every assignment to such a property, wrong about celery, which tests it first.

### Names bound further on in the module (`7f159db`, kept)
- 180 / 147 / 105, and three real errors in sqlalchemy, ansible and toolz's tests.
- Left: names bound more than once, longer chains, other mistakes with such a name.
- The stop of the checker on nltk (`x += f()` where `f` never returns) is mended, but no small program
  brings it about: only checking nltk guards it.

### The errors that were false on working packages (kept)
- Not gap work: the 24 of duckproof's 72 errors on the 44 PyPI packages of the corpus that were wrong, and
  four in the standard library. Each was mended as the rule behind it: names an enclosing function binds
  further on, star imports that give one name twice, a value only some of whose kinds fail (now a warning),
  code past a `try` that always raises, `nonlocal` in a function handed on, `super` by another name,
  `cache_clear`, `global_enum`, `frozendict`, builtins hidden by a star import.
- `near_working_code.py` holds the real errors next to these. The first version of the `nonlocal` rule lost one.
- Then 44 packages the checker had never seen, to measure it: 268 errors, 237 of them wrong. The projects it
  is worked on with say little about others. Nearly all were `class X[T](Base[T])` (53) and a module that
  replaces itself in `sys.modules` (Twisted's `reactor`, 140). Mended, with: a class put out of sight, whose
  methods may run; `coroutine.send`; what a generator's trial run hands on, which stayed marked as handed
  on; `exec` with `locals()`; names set on `builtins` under another name; a submodule imported again.
  Left wrong there: 7, in templates of virtualenv, and for PyPy and Jython only.
- Then a third 44, listed before anything ran: 143 errors, 75 wrong (52%), which is what the site says. 55 were
  one local variable named `super` in matplotlib. Mended: that, the `else` of a `try`, `__call__` in
  `__slots__`, comparisons of what is not known, a submodule with the name of what it holds, compiled
  submodules, attributes set by a text `exec` runs, names in a branch no run gets to. 69 are left, 68 right.
  The last is gevent's `test__socket.py:570`: a class put in a module is called by code not followed.
- A first version of the last rule was silent under `if __name__ == "__main__":`, and lost two real errors.
- What it says: each new set of packages shows causes the ones before did not, fewer each time (88%, 52%). A
  rate measured on packages already mended for says nothing: take new ones, and list them first.

### Undefined names one line could hide (kept)
- From the comparison with ruff: of the 37 real errors it found in the third 44 packages, duckproof said 3. A
  file that added builtins under a name not written out silenced `name::undefined` in the whole project, also
  where it only looked one up (`builtins.__dict__[name]`: mako, SQLAlchemy); so did reading `globals()`, in
  its file.
- Rule: a name is looked up in the module and then the builtins (4.2.2); reading either namespace adds
  nothing. A function that adds what it is given adds what its calls name.
- Now 25 of the 37. ReportLab went from 22 errors to 61: 37 of the 39 new are real, 14 of which ruff does not
  count as certain, or at all. Nothing changed in the 80 projects or the other 87 packages.
- Two are wrong: `paragraph.py:2294` and `:2298`, behind `bidiSort = False`. In the whole project the file's
  allowance runs out before that line, so the test never comes out as anything. Not said at all there would
  hide real errors in every long function.
- The other 12: files that do write to `globals()`, names Python 2 had (`reduce`), a name in `__all__` that is
  not there, and some with a call that may bind names.
- toolz, peewee and boltons plant no such mistake, so no score moves.
