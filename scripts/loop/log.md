# Rounds of the loop

What `/loop /close-gaps` did, newest run last. A round that was dropped is written down too, with
why: it is not tried again the same way.

Each run starts with a heading of its own and the commit it began at:

    ## Run N, YYYY-MM-DD, from `COMMIT`

and each round is one entry under it:

    ### Round N: the rule (kept | dropped)
    - Rule: what Python does, and where the reference says so
    - Change: what the checker does now
    - Caught: toolz A -> B, peewee C -> D, boltons (held out) E -> F
    - Real bugs found in working code, or why it was dropped
    - Left: what of this rule is still not caught, and why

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
