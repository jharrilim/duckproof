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

On Linux, `valgrind --tool=callgrind` on the same build says how often each function is called and
what each caller costs, at some fifty times the running time. It counts instructions, which do not
vary from run to run. Running times do: on a shared cloud machine the same binary took anywhere
from 31 to 46 seconds on SQLAlchemy. There, run the old and the new at the same time.

## Where the time goes

As of the last round, by the outermost kind of work each sample is part of:

| | django | Ansible | peewee |
| --- | --- | --- | --- |
| Function bodies checked on their own | 65% | 65% | 24% |
| unittest tests run | | | 64% |
| Modules run at import | 5% | 33% | 8% |
| Of all of it: joining the states of two paths | 16% | 14% | 23% |
| Of all of it: summaries of calls not followed applied | 5% | 46% | 13% |

peewee's time is its tests, and nearly a quarter of everything is joining states: an `if` or a
`with` in a test joins two copies of a store of thousands of objects. Ansible's is applying summaries, and
nearly all of that is two functions of `AnsibleModule`: `fail_json`, applied some 2,400 times
on a different object each time (each module makes its own), and `__init__`, applied 11 times at
75ms each.

### Why peewee takes so much longer than django

This was measured before managers put on models by a metaclass were followed. Django now takes longer than
peewee (see [Where they stand](../yardsticks/#where-they-stand)); what is said of peewee's tests is kept
for what it explains.

The two do not measure the same thing. peewee's yardstick is its repository, tests and all (45,000
of its 68,000 lines), and the checker runs the tests as unittest would, following each through the
query builder and the SQL compiler; django's is the `django` package alone. peewee's library on its
own checks in 0.37 seconds (0.45 with `playhouse`), the tests on their own in 0.5 (they cannot
follow into a library that is not part of the project), and both together in 14.3. Of those:

- 1,874 tests take 5.8 seconds, 1.2ms at the median, with nothing standing out (the slowest 200
  are half of it), and 396 `setUp`s 3.75 seconds, mostly creating tables.
- A fifth is the test database: the backend is chosen by an environment variable, which is not
  known, so the database may be any of seven classes and each call through it is followed six or
  seven times and joined. With the backend written in (a copy, not the yardstick): 11.5 seconds,
  22% fewer instructions, `setUp`s 2.18 seconds. Calls of several callees are then a tenth of
  the time; the rest is depth, both branches of each `if` in each test.

django with its query tests (`tests/queries`, 258 tests) takes 2.87 seconds where `django` alone
takes 2.7: 0.24ms and 34 statements a test, where peewee's take 3.1ms and 254. The checker does
not get into django's ORM: managers are put on models by the metaclass with `setattr(cls, name,
value)`, so `Item.objects` is `Unknown`, and nothing a test does with it is followed. peewee's API
is methods written on its model classes. A statement in peewee's tests costs about 12µs, in
django's about 7µs: peewee's states are larger (seven backends' objects, many models).

## What made it faster

From the first profile to the last of that round, with the same findings throughout (more is followed
since, and [takes longer](../yardsticks/#where-they-stand)):

| | Before | After |
| --- | --- | --- |
| peewee (repository, tests run) | 47.6 s | 14.6 s |
| Ansible | 8.5 s | 4.1 s |
| django | 4.3 s | 2.7 s |
| rich | 3.6 s | 2.5 s |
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
- **Searching last for what holds a function a call defined**, and stopping at the first. Then only
  among what was written since the run first started: the functions it defined did not exist
  before, and each part of the store keeps the number of its latest write, so the search skips
  the rest. Since each program starts from what module bodies left, peewee's tests follow its
  models where they used to give up on them, and the search over the whole store had become a
  fifth of the run: 10% fewer instructions on peewee.
- **FxHash** for the checker's maps and sets (`hash.rs`): 5 to 15%.
- **Summaries applied with less copying**: a collection's objects read from its slot, and the
  values places resolve to kept in a list that knows its objects by a set (`Members`).
- **Keeping the dict an only-read `obj.__dict__` makes out of searches by kind**: 30.6 to
  17.4 seconds on peewee. Folding was a sixth of peewee's time, and 2.97 million of its 3.2
  million folds left the summary as it was. Nearly all of them came from peewee's
  `Node.clone()`, `obj.__dict__ = self.__dict__.copy()`, run by every call that builds a query:
  reading `self.__dict__` made a dict of the query's 36 attributes, dead once copied. When
  a dict that may be any dict was handed to code not followed, every dict in the store was
  given up on, these among them, on that path only; and every join after it, in every test,
  joined the dict as made with the dict given up on, and folded its 26 objects into the same
  summary again. Nothing but the expression that made such a dict holds it, so no other value
  can be it, and it is no longer found by kind (`Slot::private`). To find this: count what
  folding changes, then which slots fold, then what wrote each side (a debug copy that keeps
  a backtrace by write number).
- **Loops that settle.** A loop that has not settled after 8 passes gives up on every object
  there is: precision lost, and 8 passes of work. Runs of such loops went from 43 to none on
  django, 62 to none on Ansible, 8 to none on peewee and 1 to none on rich, nearly all from
  objects and classes each pass made anew (rows 7 and 8 of
  [Known hazards](../hazards/#found-while-measuring)). Ansible checks in 7% fewer
  instructions and rich in 5% fewer; peewee in 1% more, django and the others within 1%. To
  find one: count the loops that give up (a debug copy that names each), then print what
  differs between a loop's passes, then where whatever differs was made.
- **Frames that name their variables with shared text.** A frame is copied the first time a
  path changes it, and freed when the path ends: 2 to 3 million variables a run, each named
  by a `String` that was allocated, copied and freed with it. Named by an `Rc<str>`, a copy
  only counts the name once more. Also: what may be unbound is not sorted again when a join
  adds nothing to it, and a join of frames without parameters does not look for them. 1.3%
  (peewee) to 5.9% (rich) fewer instructions; 4.1% on django, 3.0% on Ansible.
- **Writing through what stands for several only to what it may be**: 16.4 to 14.6 seconds on
  peewee (12% fewer instructions). A write through an object that stands for several gave up
  on what every object of its kind held. One that stands only for objects folded into one
  (closed) may only be one of those, or one that stands for several; and the variable written
  through, which then holds an object of its own with the change, held one that might be any
  of the kind, so that the next write through it gave up on every one again. It now stands
  for what the one written through did. Writes through closed objects reach 45% of the
  objects they did on django and peewee; writes that may reach any object of the kind went
  from 168 to 27 on peewee. Those left on Ansible and rich (3,000 each) are values from
  outside the program, which may be any object (`tests/fixtures/review/summary_writes.py`).
- **Handing on what stands for several only as what it may be**: 14.6 to 10.1 seconds on
  peewee (206 to 132 billion instructions). The writes above were fixed; escapes were not. A
  dict that stands for several, closed, handed to code not followed (peewee's insert options,
  made on each pass of a loop) forgot every dict in the store, some 5,000, where it could be
  one of about 300: those folded into one, and those that stand for several. Every one of the
  others was then worked out again, joined, and folded. It now forgets what
  `Heap::may_be` says it may be, as a write does (`tests/fixtures/spec/objects_and_references.py`).
  Found from a false warning in peewee's tests: `DfltM._meta.refs`, known empty, came back
  unknown. To find it: print the store id of the dict at the read, then a backtrace at each
  write of that id (`Heap::put`), then what the escape that forgot it was handing on.
- **Running a class's methods unseen in one walk**, and not following a method of the object
  called on twice. A value that may be a known method or something not known is followed for
  both, and the part not known already runs every method of the object. The first version cost
  42% on django and 14% on peewee; with these, under 4% and 2%.
- **Not running a module again for what a body it defines would write.** A module that wrote
  into an object nothing was known of runs again in a later program that knows the object. A
  `def` runs nothing (8.7), and what checking its body did is put back, but not the note that it
  wrote. Once a list that may have been changed kept naming what it may hold, `urlize` in
  django's `utils/html.py` was noted as writing into two lists of signal receivers while it was
  only being defined, and `django.forms` and all that imports it ran again: 18% more
  instructions on django, 3% with the note put back too. It looked like the cost of following
  the objects named. To find it: count the function bodies followed, with and without the
  names, then the definitions checked in each module, then why each module ran again.
- **Writing through what stands for several only to what it was made from**: 0.6 to 1.5% fewer
  instructions on five of the six projects counted, 1.5% more on peewee. The two above still
  took a closed object for any that had been folded into *some* other. Each object now has the
  numbers of those it may be (`Origins` in `heap.rs`), and `Heap::may_be_one` asks whether two
  have one in common (`tests/fixtures/spec/distinct_objects.py`). The first version cost 17% on
  django: a pass through a loop can end in several states (by `return`, or an exception), only
  one of which has its objects renamed, so the sets grew by a number each pass and 605 runs of
  loops never settled. Which numbers go by one name is now kept apart from any state. A set of
  types settles by itself; a set of identities does only if each pass gives the same ones.
- **Going again only through the effects whose inputs grew**: 17% fewer instructions over 27 typed
  packages (torchgen 37%, fastapi 25%, prompt_toolkit 19%), 19% on Ansible and 6% on rich.
  Applying a summary goes round until nothing grows. A function was gone through again, whole,
  when any attribute anywhere might hold something more, or anything it was handed or was
  returned to it did. `load_vi_bindings` in prompt_toolkit has 1,820 effects and was gone through 76
  times, mostly for one attribute that a few of them read. Each effect now keeps what it read, each
  with how many times that had grown (`Done` in `summary/apply.rs`), and is gone through again only
  once some of it has. To find it: time each visit of a function in an application, then print
  what had grown before each.
- **Telling that nothing is new without joining**: what an application gathers mostly has the value
  already. With that asked first, and an object looked for by a set in a union of many: 2 to 3%
  on the same packages.

- **Working out each place of a summary once.** Before, each effect worked out again every place
  it names, and `Write` and `Mutate` did so three times: on toolz 2.2 million places, of which
  140,000 were different and 1 million had anything new to find. The places of a finished summary
  are now steps from one another (`Node` in `summary.rs`: `self.a.b` is a step from `self.a`), and
  each keeps what it holds until a pool it reads, or the place it is a step from, changes (`Known`
  in `summary/apply.rs`). 2.2 to 1.2 seconds on toolz, a fifth less on Ansible.
- **Skipping what is already given up on.** A branch of the store says which kinds of object under it
  have something left to forget, so `escape_all` goes to those alone: 12% on SQLAlchemy. An
  earlier try at this gained nothing on redis (it is one of the ones below); SQLAlchemy, with far
  more objects of a class, is where it pays.
- **Skipping what may not be the object sought.** Which objects one may be (`Origins`) is summed up
  in each branch as 64 bits, so a search for one passes over the branches where none may be it.
  On pygments, whose lexers fill many small dicts, that search was a quarter of all time and is
  now 3%.
- **Forgetting a module's values once for each state of it** (`forget_module_values`). Each function
  is gone through seeing its module without its values, and each worked those out: 18% on
  networkx.
- **Replaying the order of imports from a plan** (`load_order.rs`). It is replayed for each module of
  each cycle and each file nothing imports, and each time looked every name up again: 21% of
  sympy.

Together, over the 80 projects and packages the gate checks, with every finding the same, warnings
too: toolz takes half the time, networkx, pygments,
Ansible and sympy a fifth to a quarter less, SQLAlchemy a sixth less, and most others up to a tenth less.

## What a definition check costs

Checking a function's definition runs none of it (8.7): what the check would do to the
program's classes and functions is put back once it is over (`Undone::log`). Classes
handed on during a check are therefore not lost for good, and are followed further: rich went
from 37.0 to 50.7 billion instructions (2.4 to 3.4 seconds): 5.7 billion from running modules
where they are first imported (`rich.traceback` and four others ran nowhere before), and 8.0
billion from the undo log, nearly all of it definitions nested in functions now called more often
(`do_replace` inside `_emoji_replace` is checked 1,651 more times). The first version cost
django 13% more as well: each check released, and put back, the same functions again (119,120
times on django), where before a function released stayed released. A function defined outside
the body being checked is no longer released there at all, which says nothing the check does
not already assume, since it takes the world outside as forgotten; that brought django back
to within 1%. To find it: count calls followed, summaries applied, definition checks, escapes
and what is put back, with and without the undo log.

## What a function's `__dict__` costs

Each run of a `def` makes an object in the store, the function's `__dict__` (data model 3.2), so
that what is set on a function is followed. The first version cost django 57% more instructions
and Ansible 67%, from two things. Every import by a name not known gives up what every module
holds, and that now took in each module-level function's `__dict__`, given up again on each of
django's 1,821 such imports; a function's `__dict__` is now given up only where it holds
objects, and otherwise the function is marked as one whose attributes are not known
(`attrs_lost`). And a write to any dict looks for the dicts that may be the same object, by
kind, among which were now every function's; a function's `__dict__` is private (`Slot::private`)
and not found by kind, since no other dict can be it. What is left is the objects themselves:
django 46.1 to 48.3 billion instructions, Ansible 67.8 to 69.4, rich 49.0 to 50.2, and peewee
129.8 to 133.4. To find it: profile both builds and compare inclusive samples function by
function (`tree.py ... inclusive 400`), then count, in the function that grew, how much it is
handed and how often.

A version in between had peewee at 118.5, and that was precision lost, not time saved: a mutant
of the 68 went uncaught. A function made in a definition check keeps a `__dict__` that the
store, put back after the check, no longer has, and the store takes an object it does not have
to stand for any of its kind. Giving up such a function gave up a "dict that may be any dict",
and with it every dict the store held. A function's `__dict__` is now a kind of its own
(`ObjectKind::FunctionDict`), which nothing else is taken to be. Found by bisecting with
switches in a build of its own (which users of `Heap::reachable` changed the outcome), then
printing what `escape_all` reached that it had not before.

## What following django's lazy strings costs

Once `setattr(cls, name, value)` under a name guarded by `hasattr` keeps the value with the class
instead of handing it to code not followed, django's lazy strings no longer give up the settings
and the app registry, and much more of django is followed with them known: 48.9 to 57.9 billion
instructions. Most of the difference is in `instantiate`: in this django, `__proxy__.__init__`
sets `__prepared` on the object, not the class, so every lazy string made runs
`__prepare_class__` again, its loop over `str`'s names included, as Python does. What the change
itself costs was taken out: lookups ask for the values a class was given by name only of the
classes that have been given some (`GivenUnseen::by_name_seen`), which left peewee, which has
none, as it was.

## What `weakref.finalize` costs

A finalizer may run after any statement, so what its summary says it may do is done again after
each (as `__del__` is run unseen there). Done plainly, that cost django 17.5 billion
instructions: django connects many receivers to a few signals, each with
`weakref.finalize(receiver, self._remove_receiver)`. The same function bound to the same signal
does the same, so each pair is kept once (to 69.8 billion), and one that changes only objects is
not run again on a store it left as it is (`Heap::state_mark`, the store's last write): 63.4
billion, against 60.5 without running finalizers after each statement at all.

## What running modules early, at an import by a name not known, costs

An import by a name not known may run any module the program has not imported. One that has run
in no program yet has no record of what it changes, so each is run there first, reporting
nothing, and then put back to not having run (`TyCheck::run_modules_not_run`). Before, such an
import gave up everything every module held, and what came after it was cheap. Done plainly,
peewee went from 157.7 to 971 billion instructions and django from 94.4 to 167. Four things
brought that down:

- **The store put back.** The early runs are only there for their records. Afterwards the store
  goes back to what it was before them, and what the records name is forgotten. What they made
  stays out of every later walk of the store and every join. peewee went from 459 to 177
  billion.
- **No test cases.** An import does not run a module's tests; a test runner does.
- **Forgetting, not handing on.** What a module that may run again changed is forgotten, as for
  a module that ran elsewhere, not handed to code not followed at each such import.
- **The spent allowance for definitions** in an early run, as a file gets once its definitions
  have used their share. The bodies are checked again where the module runs for real.

That leaves django at 133.8 billion (+42%) and peewee at 153.7 (−3%). Ansible, rich and
conduit are as they were. What is left on django is the early runs themselves: 719 modules run
twice, once early and once for real, and the early runs are a third of the probe's time. Dropping
what the early runs' `def` statements made (`defined_ids`), so that the real runs start
afresh, lost what django's models are given. It is not done.

## What running a module again in a later program costs

A module runs in the first program that imports it; later programs do again what its record
says it did. Python runs it again in each, so where its run wrote into an object that program
knew nothing of, and a later one knows it, the module runs again there (see
`TyCheck::run_here_again`). Which objects trigger that decides the cost:

- **Every object it read while nothing was known of it** (the store's read log, around the
  module's body): django went up 70%. About 190 modules ran again on the django probe, and
  most had only read something unknown, which the record already gives up on what it gave.
- **And, at first, every module that imports one run again** (its classes and functions keep
  their ids, its objects do not): 4,700 runs more on the probe, ten times as slow. Now only one
  that holds an object the earlier run made, in place of which this run made another.
- **Only the objects it wrote into** (an item or attribute set on an object that holds
  anything already, noted by `Heap::store` and the writes into what is not followed, as that
  write is kept nowhere): every yardstick within half a percent of what it was.
- **And the objects doing the record again would give up on** (written by the run and changed
  otherwise by this program, `Heap::redo_gives_up`): django and djbasic 29% more, the rest
  unchanged. About 90 modules more run again on djbasic, most for django's signals (the run
  connects a receiver, the program changed `_dead_receivers`) and its checks' `Error` objects.
  Each is one exact object, so joining what the run left with what the program holds would
  not be sound; this was kept, as `apps` then survives the import of the models in `populate`.

## What going through bodies as they are declared costs

A function with annotated parameters has its body gone through twice: with nothing known of them,
then with each holding what it is declared to be. As first written, the second cost as much as the
first or more: rich took 40% more instructions, huggingface_hub 115%. What brought that down, on 27
packages with annotations, with the same findings:

- Its calls are followed for 500 statements, not 10,000 (`DECLARED_CALL_BUDGET`).
- A call not followed is taken to do anything, not what its summary says. Summaries were 71% of
  the second pass on huggingface_hub; limiting how far calls are followed alone only moved work
  there.
- What an object inside a parameter has is worked out only under names the module reads. Building
  all of it, three deep, was 40% of the second pass on telegram. Working it out where it is read
  was cheaper still, and lost findings: the paths that had not read it joined it with nothing.

Methods are gone through this way too where they read an attribute their class is declared to have,
with `self` an object of the class. That costs the same 27 packages 13% on average (uvicorn 49%, the
most), and code without annotations nothing that can be measured (django 0.2%).

The second pass also used up the first's share of work for a file (`FILE_DEFINITION_BUDGET`), so
270 bodies of fastapi were cut short. It has its own.

Each body gone through this way used to copy the signatures recorded for its module, to put them
back after: a cost that grows with the module, paid once for each of its annotated bodies. On redis
8.2.1, whose `commands/core.py` alone has over 13,000 lines, that copy was 9.6% of all
instructions. Nothing reads the signatures while the program is checked, only the report at the
end, so the second pass now records none (`AsDeclared::now`): redis went from 20.20 to 17.57
billion instructions, peewee from 16.80 to 16.44, rich from 27.13 to 26.98.

## What keeping closures' variables cost

What a function's run held is kept once it is over if a function it defined may still read it. On
Django's source (849 files) 2,390 such runs are kept by the end, and up to 463 attributes written on
classes. Each was in one map, shared by the copies of a state until one of them wrote to it: then all
of it was copied, and where two paths met all of it was compared and joined, entry by entry, though
the two differed in one or none. So what a call cost grew with the program. The eight largest packages
of Django checked apart follow 5,143 calls at 49 microseconds each; the whole follows 147,727, and they took
143 each. The method that sets up Django's lazy strings, run 2,542 times, took eight times as long in
the whole as in the parts, half of it joining states.

The closures are now in a map whose unchanged parts are shared (`SharedMap`), as the store's are: a copy
costs nothing, a write copies the way to one entry, and a comparison or a join passes over what is
shared. Attributes of classes are joined only where the two paths differ. How many kept runs are
inside each run is counted as they are kept, not looked for among all of them whenever a body ends. (Looking
only at runs with a higher number would not do: a pass through a loop gives a run the number it had in
an earlier pass.) In three runs of the old
and the new side by side, with the same findings, Django took 37.2, 37.8 and 43.9 seconds before, and 29.2, 29.9 and
39.3 after: about a fifth less. Ansible, which keeps few closures, is as it was (11 to 14 seconds either way).

What is left on Django, by a sample of the run: joining states is still about a sixth, running modules at an
import by a name not known a tenth, and what `weakref.finalize` was given, run after each statement, about
7%. The rest is the calls themselves, and there are that many because that much of Django is
followed.

## What did not, and why

These were tried, measured and taken out. Each says something about how the checker works.

- **Searching only what there is still something to forget of,** the first time (it was done later, and
  pays on larger projects: see above). Giving up on what is handed to
  code not followed (`TyCheck::escape_all`) searches the store for what may be one of the objects
  given up on, and forgets each found. On redis 8.2.1, 88% of what it found had been given up on
  already, and forgetting it again does nothing. A mask in each branch of the store of kinds not
  yet given up on, kept exact as objects are, let the search pass over the rest: the search cost
  1.07 billion instructions, not 1.63, but keeping the mask cost as much again on writes, and
  working it out again only where an object was given up on just then left the search at 1.29.
  20.20 billion before and after.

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
- **Merging joined slots only when read** made peewee slower; see
  [Lazy joins (tried)](../lazy-joins/).
- **Shortcuts in joining frames.** Joining two paths' frames (their variables, what may be
  unbound, parameter constraints) is about a tenth of django and Ansible, in function bodies
  checked on their own. Most joins are already skipped: 2.4 million find both sides the same
  shared frame. Of the 212,000 (django) and 266,000 (Ansible) that are not, over 40% change
  nothing, but that is known only by joining each variable. Their time is spread thin: what may
  be unbound (0.08 and 0.17 seconds), the variables (0.09 and 0.15), parameter constraints
  (0.04 and 0.06), and copying a shared frame first (0.03 and 0.06), each a few hash lookups,
  clones and small allocations a name. Not re-sorting a name's paths when nothing was added to
  them, and not joining an open parameter with the same constraint on both sides, saved under
  1%, and were taken out. Skipping identical frames that have parameters would cover 3,000
  joins. Sharing a frame's variables between copies, as the store shares its slots, would not
  pay either: frames are small (6 to 11 variables at the median, at a join and at a copy, and
  rarely over 30), and a join's cost is in each name, not in going through them. What was
  done instead is under [What made it faster](#what-made-it-faster).
- **Remembering calls in function bodies checked on their own, and inside loops.** Calls are
  remembered only while running tests. Following calls is three quarters of django's bodies
  checked on their own and over half of Ansible's. So remembering was let into those bodies,
  first outside loops, then inside them too.
  - **Outside loops:** it took 605 calls again on django and 298 on Ansible, saved nothing,
    and changed no findings. Calls made again with the same arguments from these bodies take
    about 0.16 seconds on each project. Most of the rest (0.34 seconds on django, 0.57 on
    Ansible, 12 to 13% of each) are made again inside a loop, pass after pass.
  - **Why loops were left out:** soundness did not require it. A pass counts the runs of
    functions it starts, so that each pass gives the same runs the same activations and the
    loop settles (`activation_for`). A call taken again skipped that count. Recording the runs
    a remembered call started, and counting them when it is taken again, fixes it.
  - **Inside loops:** 3,649 calls were taken again on django and 4,895 on Ansible, with the
    same findings. It was no faster: django 2.81 to 2.78 seconds, Ansible the same, and peewee
    (16.8 to 17.5) and rich (2.70 to 2.87) slower. Recording costs little. But the calls taken
    again are the cheap ones, and the costly ones are each kept from being taken again by
    something of their own:
    - **The arguments differ from pass to pass** (0.59 seconds on Ansible, 0.08 on django).
      A loop's join widens values, and objects made in a pass are new each pass.
    - **The reported pass starts from the same state as the last silent one** (0.17 and 0.03
      seconds). Calls in it are made from the same state, but not silently. Being silent
      changes what a call does, not only what it reports: a loop inside it skips its own
      reported pass, and some findings are not kept. So whether a pass is silent is part of
      what a call is remembered by.
    - **The world epoch moves** (0.30 seconds on Ansible, nearly all `template` and
      `check_conditional`).
    - **The call defines a lambda** (0.29 seconds on django, `prefix_validation_error` and
      `regex_helper.normalize`). Inferring a definition's body forgets the store's values in a
      copy that is put back, and the count of forgettings still moves. Not counting it there
      only moves these calls to the next reason: each lambda keeps a new frame of its call,
      so what closures hold differs every time.
  - **Calls that run out of their budget** are never remembered: 5.4 seconds on peewee, in
    tests. A call from the top of a test that runs out is put back and taken from its summary,
    so one repeated from the same state could be skipped. Of 667 such calls, 300 changed
    nothing but the store, and none was made again from the same state.
- **Narrowing writes through declared values.** A write through an object that may be any of
  its kind (open) still reaches every object of the kind. After writes through closed objects
  were narrowed (above), almost all that are left go through values taken on trust from an
  annotation:

  | | Source | Writes | Objects reached |
  | --- | --- | --- | --- |
  | rich | `_traverse`, its recursive calls cut short, its declared return taken | 2,977 | 5.7 million |
  | Ansible | lists `glob.glob` returns | 3,110 | 950,000 |
  | django | `groupdict`, `os.walk`, `re.split`, `os.environ.copy` | 81 | 49,000 |

  The library's are new objects each call, which a write through can reach nothing else of;
  saying so would need a list of the stub functions that return new objects, leaving out those
  that may give back one that exists (`vars()`, `globals()`, anything typed by a type
  variable). rich's may be any instance `_traverse` reaches, as taken. Letting every such
  write reach only its own object, unsoundly, to see what is at stake: 5.3% fewer
  instructions on rich, 1.2% on Ansible, 0.7% on django, and the same findings. Not done.

## Where to go next

- **Joining** is still a quarter of peewee, after the change above; the counts here are from
  before it. Counted on peewee: 485,000 joins, of 14 million slots
  written on either path since it split. 9.5 million of them were objects that existed before
  the paths split and were written on one path only. More than half come from one place: a call
  of one of several callees (peewee's database, one of seven backends), each followed from the
  same state and the seven joined, some 1,300 slots a join (`call.rs`).

  Whether most of what is joined is dead (reached by nothing) could not be settled. Objects a
  call made were counted dead when it returned if nothing reached them from: frames, callers'
  frames, modules, kept closures, class attributes (written on a path, and in each class), the
  class a metaclass is making, `defaultdict` factories, what running calls were handed, the
  stub cache, the states kept for `try`, the caches of remembered calls and of applied
  summaries, the modules' snapshots kept between files, and, as the checker itself reaches
  objects, the other members of a group of alternatives and every object of a kind a live
  summary may stand for. About half were still dead (59,000 of 115,000 in one call of twenty);
  but objects counted dead were then read millions of times and written back into live ones,
  half of those in definition checks, the rest around peewee's connections, nearly all of them
  made while peewee's metaclass makes its models (`set_primary_key`, `add_field`,
  `Field.bind`). What holds them was not found. So a collector, which is sound only if it knows
  every holder, is not to be built on this.

  What the hunt did show is that the checker reaches objects by kind as well as by reference:
  an open summary object may be any object of its kind, and a group's members are written
  together. Widening what is live that way added 4.3 million objects. Giving up on a value
  that holds such a summary writes every object of its kind that may be one of those given up
  on, live or not.

  Measured by why each joined slot was last written: of 11.1 million joined slots on peewee,
  9.0 million (80%) were last written by ordinary evaluation, and 2.0 million (18%) by giving
  up on objects found by kind; giving up on objects reached by reference, and writing through a
  summary to each object it may be, are 1% or less each. Those found by kind are 2.85 million
  of the 10.3 million writes to the store, more than a quarter, but they make less than a fifth
  of the joining: removing them all would save about a tenth of peewee's time at most. The
  joining is mostly real work, the seven backends' calls changing the same objects in
  different ways.

  Almost none of what is merged is read before it changes again (77% of merged slots are
  merged again first, 21% overwritten, 1.5% read), which suggested merging only when read.
  Built for the slots that cannot fold or drop objects, it was slower: a slot merged again
  before a read still needs every join once it is read, and the slots that can be left for
  later are the cheap ones. See [Lazy joins (tried)](../lazy-joins/). The join's time was in
  folding objects into summaries, and folding was nearly all one kind of dead object written on
  one path (above). Other objects only an expression holds, written by kind on one path and
  joined ever after, were looked for the same way, by where each object was made: of 5.9
  million slots joined on peewee, 1.3 million had a side last written by a give-up by kind.
  Nearly all are a call's `**kwargs` dict, dict and list displays, the namespace a metaclass is
  given, and `cls.__dict__`. Only the last can be made private (where it is only read: 17.3 to
  16.6 seconds); the others are held by a name, and could be left out only by knowing they are
  dead, which is not to be had (above). Ansible and django join a hundredth of what peewee
  does. Smaller: the boxed parts of a type not yet shared (a dict's
  key and value, a list's element), and the deep comparison of a union's members.
- **Applying a summary** costs about half a millisecond per function it reaches in
  `AnsibleModule.__init__`. It is not repeated work; each visit would have to be cheaper, or the
  call followed instead.
- **Threads.** Tests (64% of peewee) and function bodies checked on their own (65% elsewhere)
  are most of the time and separate from each other. Types hold `Rc`s, so each thread would need
  its own copy of the state.
