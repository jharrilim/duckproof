---
title: Performance
description: How to measure and profile the checker, where its time goes, and what was learned making it faster.
---

The checker is timed on the [yardsticks](../yardsticks/). A change that makes it
faster must leave what it finds unchanged: the yardstick findings, the tests (ground truth among
them) and the mutants caught (see [Mutation runs](../testing/#mutation-runs)).

## Timing

```bash
YARDSTICKS=~/source/repos bash scripts/yardsticks.sh time OLD_BINARY NEW_BINARY
```

One run of each, a project at a time. Runs of the same binary differ by about 0.15 seconds on
Django and Ansible and by about a second on peewee, so a difference smaller than that needs
three runs of each to be believed. Time with nothing else running: a mutant round beside it
makes every number wrong.

## Profiling

`scripts/profile/` samples a run with macOS's `sample` and reads the report:

```bash
CARGO_TARGET_DIR=/tmp/prof CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release
scripts/profile/sample.sh /tmp/prof/release/duckproof ~/source/repos/peewee . 60 peewee.txt
uv run --no-project python -I scripts/profile/tree.py peewee.txt phases
uv run --no-project python -I scripts/profile/tree.py peewee.txt inclusive 60
uv run --no-project python -I scripts/profile/tree.py peewee.txt children "heap::Heap::merge"
uv run --no-project python -I scripts/profile/tree.py peewee.txt callers "ty::Ty::join" 3
```

`phases` says which kind of work the time is in; `children` and `callers` follow it down and up.
The checker runs on a thread of its own, which the reader picks. `sample` gives a frame's offset,
not its line: `dsymutil` the binary and `atos -o BINARY -l LOAD_ADDRESS ADDRESS` turn one into a
line, though a function inlined into another is all one line.

A profile says where the time is, not why. Counting is the next step: what a function is called
with, how often a cache answers, how many rounds something takes. Add counters to a copy built
in another target directory, and put the sources back before committing.

## Where the time goes

As of the last round, by the outermost kind of work each sample is part of:

| | django | Ansible | peewee |
| --- | --- | --- | --- |
| Function bodies checked on their own | 65% | 65% | 22% |
| unittest tests run | | | 72% |
| Modules run at import | 5% | 33% | 5% |
| Of all of it: joining the states of two paths | 16% | 14% | 50% |
| Of all of it: summaries of calls not followed applied | 5% | 46% | 7% |

peewee's time is its tests, and half of everything is joining states: an `if` or a `with` in a
test joins two copies of a store of thousands of objects. Ansible's is applying summaries, and
nearly all of that is two functions of `AnsibleModule`: `fail_json`, applied some 2,400 times
on a different object each time (each module makes its own), and `__init__`, applied 11 times at
75ms each.

## What made it faster

From the first profile to the last, with the same findings throughout:

| | Before | After |
| --- | --- | --- |
| peewee (repository, tests run) | 47.6 s | 29.3 s |
| Ansible | 8.5 s | 4.4 s |
| django | 4.3 s | 2.7 s |
| rich | 3.6 s | 2.6 s |
| toolz | 0.76 s | 0.49 s |

- **Reading a package's directory once.** Working out the order modules are imported in asks,
  again and again, whether a name is a submodule of a package, and each time read the
  directory from disk: 15% of django.
- **Keeping the record of reads small.** A remembered call records what it reads; each
  recording copied and sorted the whole log, and each one around it sorted it again: 10% of
  peewee.
- **Joining with less copying.** Two values of one kind are merged directly, not copied into a
  union to be merged and compared again; a joined value is folded only where a union in it has
  two objects of one kind, which is asked first without copying it.
- **Sharing types between copies.** An object's attributes, a dict's entries, a list's items
  and a function value's parameters and return type are `Shared<T>` (an `Rc`): a copy costs
  nothing, two copies are equal at a glance, and one changed through a copy is copied then.
  12 to 17% everywhere.
- **Handing many values over at once.** An import by a name not known gives up on what every
  module holds; given up on one value at a time, the store was searched for what may be one of
  them once per value. Searched once for all of them: a quarter of Ansible.
- **Searching last for what holds a function a call defined**, and stopping at the first.
- **FxHash** for the checker's maps and sets (`hash.rs`): 5 to 15%.
- **Summaries applied with less copying**: a collection's objects read from its slot, and the
  values places resolve to kept in a list that knows its objects by a set (`Members`).

## What did not, and why

These were tried, measured and taken out. Each says something about how the checker works.

- **Keeping a copy of the store makes later writes slower.** The store is a tree whose nodes are
  shared between copies and changed in place when only one holds them (`Rc::make_mut`). Keeping
  a copy (to compare against later) makes every later write copy its path: Ansible went from 7.3
  to 9.2 seconds. To tell whether the store changed, keep its place in its history (the head of
  its chain of writes, which is never changed in place), or the slots of the objects that matter
  (`Heap::snapshot`).
- **Global counters cannot tell whether a path's state changed.** `Mark` counts objects made and
  writes done across every path; switching back to another path's state does not move them.
  Anything that skips work "because nothing changed" has to compare the state itself.
- **Skipping an import by name that had been seen in the same state** never fired: Ansible's
  plugin loader writes something between any two imports. What was repeated was the search, not
  the state; doing it once for all values was the fix.
- **A set for `Heap::reachable`'s "seen already"** was slower than going through the list: most
  of what a value reaches is a handful of objects.
- **Comparing two slots once, not twice, when joining** changed nothing measurable.
- **Letting the summary cache answer when only literals differ** (`fail_json(msg="...")` with
  another message) never fired on the yardsticks: its misses were a different receiver, one
  object per module, which the cache rightly cannot treat as one.
- **Searching only what was written since a call began, for what holds a function it defined,**
  is wrong: the passes of a loop share one activation, so a function defined in an earlier pass
  has the same id, and an object written then can hold it.
- **Sharing the empty parameters and return type of `slim` functions** changed nothing.

## Where to go next

- **Joining** is still half of peewee. The rest of the boxed parts of a type (a dict's key and
  value, a list's element) could be shared too, and a union's members are still compared deeply
  to find the ones of a kind.
- **Applying a summary** costs about half a millisecond per function it reaches in
  `AnsibleModule.__init__`. It is not repeated work; each visit would have to be cheaper, or the
  call followed instead.
- **Threads.** Tests (72% of peewee) and function bodies checked on their own (65% elsewhere)
  are most of the time and separate from each other. Types hold `Rc`s, so each thread would need
  its own copy of the state.
