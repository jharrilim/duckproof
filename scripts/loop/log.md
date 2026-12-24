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
