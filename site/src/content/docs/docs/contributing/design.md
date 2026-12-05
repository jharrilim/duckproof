---
title: The evaluation model
description: What duckproof works out about a program, how, where the model falls short today, and what it is moving to.
---

duckproof evaluates a program to find out, at each point, what each name and each object may
hold: as precisely as the source determines, and never claiming more than it does. Its findings
are consequences of that evaluation, not separate rules. This page sets out the model: first
the commitments it keeps, then how it works today, then where it falls short, and then the model
it is moving to and in what steps.

It is a design page. Where it says how the checker works today, it describes the code as it is;
where it says what the model should be, that is a target, marked as such.

## Commitments

These hold whatever else changes.

- **Errors are proven.** An error says that something fails on every path that reaches it, for
  every value it may be given. A warning says that it is a likely mistake: it fails on some path,
  or for some value, or rests on something Python does not enforce (an annotation, a stub). See
  [Errors and warnings](../../errors-and-warnings/).
- **Precision gaps are bugs.** Where the source determines what a value is, a result of `Unknown`
  is a defect of the checker, not a limit of the problem.
- **Library code is declared, not emulated.** What the standard library does is taken from its
  type stubs, and where those say too little, from a declared summary of its effects. The checker
  does not run it. Operations on values written out in the source (numbers, strings, booleans) are
  worked out, as Python would.
- **Results do not depend on the order of the work.** The same program gives the same findings
  whatever is evaluated first. (Today this does not quite hold: see
  [Where it falls short](#where-it-falls-short).)
- **Python 2 code is in scope.** Code that still runs on Python 2 is checked as Python 2 code.
- **Each rule is checked against Python.** A rule is justified by what Python does, and confirmed
  by the ground-truth tests, which run the same code under Python, and by the yardsticks: real
  projects that work, on which a new finding is a false one. The mutation runs measure the
  result; they do not motivate a rule.

## The model today

### Values

A value is one of:

- **A value written out**, known exactly or by its type: `Literal[3]`, `int`, `str`,
  `Literal["sqlite"]`, `None`, a tuple of values.
- **An object, by reference.** Every instance, list, set and dict is an object in the store (the
  heap), and a value refers to it; what it holds is kept there, once, so that every name for it
  sees the same changes.
- **A function or class of the project**, or of the standard library (a stub).
- **One of several values** (a union): `SqliteDatabase | PostgresqlDatabase`, `str | None`.
- **Declared**: taken on trust from an annotation or a stub. Whatever is worked out from it rests
  on the annotation, which makes an error found from it a warning.
- **External** (shown as `Unknown`): a value from outside what the checker follows, about which
  nothing is known.
- **Lost**: a value the checker can no longer say exactly, which may be one of some objects, or
  something else (also shown as `Unknown`). See [Kinds of value that are not
  known](#kinds-of-value-that-are-not-known).
- **`Never`**: no value; the element type of an empty collection.

A parameter that is not given a value collects what its uses require of it, as a structural
type (a *duck constraint*); calls are checked against it.

### Objects

- **One object per allocation.** Each `Box()` or `[]` evaluated makes its own object. Objects made
  in a loop, or that may be any of several, can be folded into one *summary* object that stands
  for any of them; a write to a summary only may have happened to any one of them.
- **Collections are followed item by item** while they are small: a list's items in order, a
  dict's entries under keys written out or under classes, up to 64.
- **Alternatives.** One call of what may be any of several classes makes one object, of one of
  them: on the path where it is a `SqliteDatabase`, there is no `PostgresqlDatabase`. Such objects
  are recorded as a group of alternatives. A write through "any of them" is made to each, a
  method they share runs once for whichever it is, and where a call splits by class each object
  keeps the state its own path left. *Since step 5,* the group is part of each object in the
  store (`Heap::make_alternatives`), where the rule that follows from it is stated.

### Flow

Statements run in order. A condition whose value is known takes one branch; otherwise both are
taken, each with what the condition tells it (`x is not None`, `isinstance`, `issubclass`,
`hasattr`), and the two states are joined where the paths meet. A loop is run until its state
stops changing (up to eight passes), or item by item when what it goes through is known item by
item. A join is where precision is lost: a name that holds `1` on one path and `"a"` on the other
holds `int | str` after it.

### Calls

A call of a function or class of the project is *followed*: the body is evaluated with the
arguments the call gives, as if inlined, and what it returns and what it does to objects are what
the call returns and does. A call of something that may be any of several callees calls each
from the same state and joins what they leave. Following has limits, so that evaluation ends:

| Limit | Value | What happens when it is reached |
| ----- | ----- | ------------------------------- |
| Call depth | 32 | The call is not followed |
| Calls of one function inside each other | 8 | The call is not followed |
| A call handed exactly what a running call of the same function was | 1 | The call is not followed |
| Statements for one call made from code not itself in a call | 10,000 | The rest of the call is not followed |
| Statements for one module-level statement | 2,000,000 | The module's values are forgotten |
| Statements for one function definition | 100,000 (2,000 once a file has used 300,000) | Nothing is claimed about the function |
| Statements for a metaclass to make one class | 100,000 | The rest of its work is not followed |
| Callees of one call taken in turn | 8 | The call is a call of something not known |

A call that is not followed is treated as code that is not followed (below). *Since step 4:* a
call the limits stop, or whose budget runs out, is taken from the function's summary instead
(see [Calls](#calls-1) under the model it is moving to); the rule below is left for bodies a
summary does not describe.

### Definitions

Each function body is also checked on its own when it is defined, against a copy of the state in
which the values of names it can see are forgotten (it runs later, when they may hold something
else). That copy is thrown away. What remains is what the body requires of its parameters, what
it returns, and its *effects*: the names whose values its body changed. A body that errs for every
call reports there.

### Code that is not followed

Code the checker does not follow (the standard library, a call over the limits, code run by
`exec`) is assumed to do anything to what it can reach, and nothing else. The rules are in one
place, `crates/tycheck/src/infer/unseen.rs`, which every other part goes through:

- **What it is handed escapes:** each object reachable from it may now hold anything, and is
  forgotten; each class it reaches may be changed, so what its methods are is no longer certain.
- **A module's namespace it is given** (`exec(code, globals())`) is handed to it whole, and any of
  the module's names may be rebound.
- **A function it is handed is released:** it may be called at any time from then on. So may every
  function it reaches, and every name it reads may be changed at any time; its effects happen.
- **Run unseen**, a function of the project does what its recorded effects say.

A function's names are read where the function reads them: a module-level function's in its own
module, whatever module is running when it is released or run.

### Modules and tests

A module runs when it is first imported, as Python runs it. When it has run, its test classes'
tests are run as unittest would run them, each from the state the module left, which is put back
afterwards. Methods of test classes are released only once every module has run, since unittest
calls them only then. *Since step 5,* that is said by the `unittest` library module: a released
function runs when the code holding it runs it, any time from then on unless a library module
says it runs only once every module is imported (`TyCheck::runs_after_import`).

### Findings

A finding is reported where an operation fails on the values the evaluation found: an error if it
fails on every path to it and for every possible value, a warning otherwise. A call that fails
inside a followed call is reported at the call, as an error if every path through the callee
fails and as a warning if some do.

## Where it falls short

These are the inconsistencies the recent rounds ran into. Each was patched where it showed up;
the point of this page is to stop patching them one at a time.

### `Unknown` means four different things

| Meaning | Where it comes from | What should follow from it |
| ------- | ------------------- | -------------------------- |
| A value from outside, about which nothing is said | An unknown module, a stub that says `Any`, an untyped parameter | Nothing: it is not an object the checker tracks |
| A value the checker lost track of | A join of a known object with something unknown, a forgotten object | It may still be the objects it was: what is done through it may be done to them |
| What code not followed left behind | A call not followed, an escaped object | Whatever that code may have done, and no more |
| What the checker ran out of work for | A budget or limit | Not that anything happened: only that the checker did not finish |

These were one value. Joining a known object with `Unknown` gave `Unknown`, which names no
object; to stay sound, the checker then forgot the object and everything it reaches. That
cascade is how peewee's test database was forgotten in every test module. The first two meanings
are now separate (`External` and *lost*, below); the last two are still `External`.

### Budgets decide results

When a budget runs out, the rest of the call runs unseen, which is sound but loses everything the
call does. Where that happens depends on how much work came first, so a change that makes one part
more precise can make another part less so. A toolz mutant was reported as an error only because
a test helper happened to be followed before its test ran out of budget; after a change elsewhere,
the budget ran out earlier, and the helper (which runs `exec` in the module's namespace) ran
unseen. The old answer was not proven either, but it should not have taken a change of budget
order to show it.

### The contract for code not followed is applied in many places

What happens to what code not followed is handed is decided separately for stub calls, calls over
the limits, `exec`, escaped objects, released functions and recorded effects. They have not
always agreed:

- `exec` run in the module's namespace forgot the module's values when it was followed, but did
  not treat them as handed to it, as code run unseen does (now fixed).
- A released function's free names were looked up in the module that was running when it was
  released, not in the module the function belongs to: what that module held under the same name
  was given up, and what the function really reaches was not (now fixed).
- `globals()` called by code that is followed forgets the module's values, but the dict it gives
  is not followed: something written into a class through it is not seen.
- A variable that held one object was taken to have been changed only in what the object held; one
  that held one of several objects was taken to have been rebound (now fixed).

### Knowledge of libraries and frameworks is spread out

`functools.wraps`, `unittest`'s test classes and skip decorators, `mock.patch`, metaclasses and
`type()` each have handling of their own, written where the case was met. Some of it is a declared
summary of what the library does; some of it is a local rule in the evaluation.

### Some notions are added rules, not parts of the model

Alternatives, holding back what test methods release, and following a union of callees from one
state are each sound, but each is a rule in one place, without a stated invariant that the rest
of the checker keeps. *Step 5:* alternatives are now kept by the store with their
invariant, holding back test methods is the `unittest` library module's, and following each of
several callees from the same state is the rule for calls (under Calls above), which alternatives
only add to: each object keeps what its own call left.

### What checking a definition leaves behind

A definition is checked on a copy of the state that is thrown away, but some of what it does is
not in the state: which functions are released, which classes may have been changed. Those marks
stay, so checking a function that is never called can make a class's method uncertain everywhere.

## The model it is moving to

### Kinds of value that are not known

`Unknown` becomes three kinds of value:

- **`External`** (`Ty::External`): a value from outside the project. It is no object the checker
  tracks; nothing is reported of it. *Done.*
- **Lost**: something the checker cannot say exactly, which may be one of some objects. It is the
  union of those objects and `External`, built only by `Ty::union` (and `Ty::lost`), with
  `External` last; `Ty::lost_objects` gives the objects. Because it is a union, everything that
  goes through a union member by member already does the right thing with it: reads give what each
  object holds or `External`, and writes and hand-offs reach each object. Checks that would report
  something of one member ask `Ty::is_lost` first, and say nothing. A separate value was weighed
  and set aside: every place that looks at values would then need a case for it, and one that fell
  through to a default could report something false. *Done.*
- **`Unfinished`**: what a limit cut short. It is not a value of its own either. A call that a
  limit stops (calls inside one another, a function inside itself) is not followed, and one
  whose budget runs out is put back as it was before it started; either is then taken from the
  function's summary (below), so what was done before the cut decides nothing. What the summary
  says the call may return is a lost value. Only a body the summary does not describe (`exec`,
  `locals()`, an `import` in it) is still code not followed when it is cut short. *Done.*

A join of a known object with any of them keeps naming the object, so nothing is forgotten
because of a join.

### Objects

The store keeps, for each object, whether it is exactly one runtime object, a summary of several,
or one of a group of alternatives; and it never loses track of which objects a value may be.
An object is forgotten only when code not followed can reach it.

### One contract for code not followed

One module, `infer/unseen.rs`, decides what running code not followed does, given what it is
handed, the module namespace it is given and the functions it may call; stub calls, `exec`, calls
over the limits, released functions and recorded effects all go through it. A function's free
names are resolved in its own module. *Done*, apart from `globals()`.

### Calls

Each function has an *effect summary* (`infer/summary.rs`), worked out once from its body, for
any arguments: what it may do to *places* (what a parameter was handed, what a name outside it
holds, what a call it makes returns, each followed by attributes or by the items it holds). An
attribute of one may be set to what another holds; what one holds may be changed in place; one
may be handed on (raised, set on a name outside, kept by a function defined in the body, which
may run later); and calls are made, whose callees are decided where the summary is applied.
Which branch runs and in what order do not count: an effect listed may happen, any number of
times, and a local name may hold whatever is assigned to it anywhere in the body.

A call that is not followed is applied its callee's summary (`infer/summary/apply.rs`). The
places are resolved against what the call was handed and what the state holds; each call in
the summary reaches the functions it may, whose summaries are resolved in turn, one context per
function, until what they are handed and return settles. Only then is the state changed, and
as *may* happen: an attribute that may be set keeps what it held as one possibility, a changed
collection keeps what it held, and both are lost values. What the call may return of what the
caller had is a lost value too; what it returns inside something it made, the caller cannot
follow, so that is handed on. An application is kept with what it read of the state (the
objects, the classes, the names outside the functions) and what it did; handed the same and
finding the same there, it is done again from what was kept rather than worked out again. The
contexts are gone through only while something they went on grows.

This replaces the coarse rule, under which a call not followed forgot everything the function
reads. Whether a call is followed or summarised still depends on the limits; what a summarised
call does no longer depends on how much work came before it.

#### The table of calls (tried, not adopted)

Following a call still means evaluating the callee's body from scratch, in the caller's state,
every time: a call in a loop is followed again on each pass, and a function that calls itself is
followed inside itself until a limit stops it. The work multiplies with each level of calls, and
only the budgets bound it. Step 6 tried to keep followed calls in a table and do them again from
it, and to settle recursion as a fixed point instead of cutting it off. It was built, checked
and measured, and taken out again; what it showed is kept here, for whoever tries it next.

What was built:

- **An entry** was a call of one function with what it was handed, the objects by which object
  they are, in a context that decided nothing it did differently. It held what the call read
  (each object, recorded as a tree of the reads of the calls in it, so that recording did not
  cost more the deeper the calls went; each class and function, by when it last changed; the
  variables of the modules and closures) and what it did to the objects. A call matching an
  entry whose reads still held was done again from it, with the objects it made made anew, and
  charged the work the call had taken, so that the table changed nothing but how long checking
  took. A call that changed anything else was not kept; by the end that excluded only reports,
  cuts by a budget or a limit, and changes to classes, functions and variables that existed
  before the call (the functions and classes it made, its own closures and its counts of
  changes to classes were kept).
- **A call of a function handed exactly what a running call of it was** did what the function's
  summary says it may, and gave what the running call had been found to return so far, nothing
  at first, or what the definition returns when that is only plain values; the running call
  was followed again until that settled. Nearly every call a limit stopped was such a call
  (in peewee, 136,880 against 3,093 stopped at eight calls inside each other, and none at 32
  deep).

What it found, with the findings of every yardstick, test and quick mutant round exactly as
before:

| | toolz | rich | Ansible | peewee |
| --- | --- | --- | --- | --- |
| Before | 1.02 s | 3.70 s | 4.32 s | 23.1 s |
| With the table and the fixed point | 0.63 s | 3.95 s | 4.34 s | 22.6 s |

Settling recursion alone made toolz slower (1.36 s: a call is followed again until it settles);
the table more than made that up there, and Django and bottle were a little slower. On peewee
about 74,000 calls were kept and some 17,000 to 24,000 done again; on rich, 23,000 and 5,700.

Why it did not pay: a call kept was mostly not done again because something it read had changed
by the time the same call was made. With one object per allocation and every object followed,
two calls that look the same seldom find the same state, so a table keyed exactly gets little
use; the earlier count of seven calls in ten repeating had compared what calls were handed, not
what they read. Making more kinds of call keepable added entries, not reuse. It did not change a
finding either, so the fixed point bought no precision on these projects. Against about a
thousand lines that every later change to the evaluation would have to keep right, it was taken
out.

What would make it pay is a coarser key: a call keyed by the classes of what it is handed rather
than by which objects, its result checked more loosely. That is how such tables usually get
their reuse, but its results would no longer be exactly what following the call gives: a
trade of precision for time, to be designed as such if it is wanted.

### Library modules

What the checker knows about a library beyond its type stubs lives in one place,
`crates/tycheck/src/infer/library/`, laid out as the library is: one Rust module per Python
module, and in it the handling of that module's functions and classes.

| Module | Handles, for example |
| ------ | -------------------- |
| `builtins` | `len`, `str`, `int`, `bool`, `sorted`, `dict`, `isinstance`, `issubclass`, `exec`, `globals` |
| `functools` | `wraps`, `partial` |
| `unittest` | `TestCase`, `skip`, `skipIf`, `skipUnless` |
| `unittest.mock` | `patch`, `patch.object` |
| `copy` | `copy`, `deepcopy` |
| `atexit` | `register` |

- **One way in.** A registry maps a function's qualified name, as the stubs name it
  (`functools.wraps`, `unittest.case.skipIf`, `builtins.sorted`), to its handler. The evaluation
  asks it at one point, where a call reaches a library function, and has no special cases for
  named libraries elsewhere.
- **Declared, not emulated.** A handler says what the function does with its arguments, through
  a few shared helpers: return this argument, call this argument now with these values, keep it
  (so it may be called later), run this method of it, change this attribute of it, hand it to
  code not followed. It does not re-implement the library. `functools.wraps(f)(g)` returns `g`;
  `unittest.skipIf(c, r)(cls)` sets `cls.__unittest_skip__` and returns `cls`, calling nothing;
  `sorted(xs, key=k)` calls `k` on each element of `xs` and returns a new list of them.
- **The contract is the default.** A function with no handler is code not followed: everything
  it is handed escapes. A handler can only say that a function does less than that.
- **Each module has a test,** run against Python.

What stays in the evaluation is the language itself: statements, operators, attribute lookup,
and working out values written out (`int("3")` is `3` because Python says what that is).

### Findings

Unchanged in substance: an error when the operation fails on every path and for every value,
with nothing `External` or lost involved; otherwise a warning, or nothing.

## Steps

Each step keeps the tests, the ground-truth tests and the yardsticks as they are, and is measured
with a full mutation round. The mutation counts may move either way; a step is judged by whether
it makes the model match this page.

1. **Separate the kinds of unknown.** *Done:* `Unknown` is `External`, and a lost value is
   defined in one place, with the rule that nothing is reported of it. No finding changed.
2. **One contract for code not followed.** *Done:* the rules are in `infer/unseen.rs`, with the
   contract written at its top, and released functions' free names are resolved in their own
   module. Yardsticks and mutant counts did not change; a two-module test shows the fix.
3. **Library modules.** Make the registry and the helpers in `infer/library/`; move
   `functools.wraps` and unittest's handling into `functools` and `unittest`, and add `skip`,
   `skipIf` and `skipUnless` there (so a skipped test class is no longer handed to code not
   followed); then `unittest.mock`, `copy`, `atexit`, and last the builtins, out of
   `infer/call.rs`. *Done, for what the checker knew:* `atexit`, `builtins`, `copy`,
   `functools`, `inspect`, `threading`, `unittest` (with the skip decorators) and
   `unittest.mock`. Builtins are called by their own names rather than through a stub, so
   `builtins` is asked where a call is of a name the module gives no other meaning, not through
   the registry; `unittest.mock`'s patching is recognised by name too, since the `mock` package
   has the same names and no stub. Still outside: `contextlib.contextmanager` (in the handling
   of `with`) and what `isinstance` knows of builtin classes (in the handling of calls).
4. **Summaries of calls, and budgets that fall back to them,** with `Unfinished` for what a
   limit cuts off. *Done, for effects:* every function has an effect summary, and a call the
   limits stop, or one whose budget runs out (put back as it was first), is applied it instead
   of being handed to code not followed. A call no longer forgets what the function only reads
   (a test shows a counter's other attributes, and a module's configuration object, kept
   through a recursion past the limit). Yardsticks and mutant counts did not change. Not
   done: reusing what a *followed* call did (see Calls above), and the slowdown. Forgetting
   an object already given up on is now skipped, which took peewee from about 18.5 to 16.3
   seconds; but keeping more known makes some code followed further before a limit stops it
   (peewee's `sort_models`, which recurses through every model), so with summaries peewee takes
   about 23 seconds, rich 3.7 (from 2.7) and toolz 1.0 (from 0.3); Django and Ansible are as
   before.
5. **Revisit the added rules.** *Done:* alternatives are a property of each object in the
   store, carried through copies and joins with the rest of what the object holds, with the
   invariant written where groups are made: on any path at most one of a group exists, so a
   value that may be any of a group is exactly one object on each path. Writes, calls and now
   `del` follow from it (a `del` through such a value was handed on before; it is now made to
   each, and a test shows it). Holding back what test methods release is what the `unittest`
   library module says of code that holds a test class: it runs its methods once every module
   is imported. Release now says *when* the code holding a function may run it, any time unless
   a library module says otherwise. Yardsticks and mutant counts did not change. Still a rule of
   its own: what checking a definition leaves behind (see above).
6. **The table of calls** (under Calls above). *Tried and not adopted.* Since step 4, keeping
   more known lets code be followed further before a limit stops it, and peewee takes about 23
   seconds (from 18.5), rich 3.7 (from 2.7) and toolz 1.0 (from 0.3). A table of followed calls,
   done again from what it kept, and recursion settled as a fixed point were built, with the
   findings of every yardstick, test and quick mutant round unchanged; but they made toolz much
   faster, peewee a little, and rich, Django and bottle a little slower, and changed no finding.
   Calls that look the same seldom find the same state, so an exact table gets little use (see
   Calls above). The slowdown is the cost of what step 4 keeps known, and stays.

Only after these does work on particular mutants (such as [the 68](../../coverage/history/the-68/))
resume.
