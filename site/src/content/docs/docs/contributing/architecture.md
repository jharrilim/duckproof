---
title: Architecture
description: How duckproof turns Python files into findings, from the command line to the evaluation and back.
---

duckproof does not check rules against the source one at a time. It evaluates the program, as
far as the source determines, to find out what each name and each object may hold at each
point, and reports where an operation fails on what it found. A call is followed into the
function it calls, with the arguments it is given; a condition whose value is known takes one
branch; a loop is run until its state settles. Its findings are consequences of that evaluation.

## Commitments

These hold whatever else changes.

- **Errors are proven.** An error says that something fails on every path that reaches it, for
  every value it may be given. A warning says that it is a likely mistake: it fails on some path,
  or for some value, or rests on something Python does not enforce (an annotation, a stub). See
  [Errors and lints](../../errors-and-warnings/).
- **Precision gaps are bugs.** Where the source determines what a value is, a result of `Unknown`
  is a defect of the checker, not a limit of the problem.
- **Library code is declared, not emulated.** What the standard library does is taken from its
  type stubs, and where those say too little, from a declared summary of what it does with what
  it is given. The checker does not run it. Operations on values written out in the source
  (numbers, strings, booleans) are worked out, as Python would.
- **Python 2 code is in scope.** Code that still runs on Python 2 is checked as Python 2 code.
- **Each rule is checked against Python.** A rule is justified by what Python does, and confirmed
  by the ground-truth tests, which run the same code under Python, and by the
  [yardsticks](../yardsticks/): real projects that work, on which a new finding is a false one.

## From files to findings

<figure>
<svg viewBox="0 0 720 560" role="img" aria-labelledby="arch-title arch-desc" style="width: 100%; height: auto; max-width: 720px;">
<title id="arch-title">How duckproof turns Python files into findings</title>
<desc id="arch-desc">The cli crate finds the files and runs a check. The hir crate parses each file and lowers it to HIR. In the tycheck crate, each module is run where it is imported: statements and expressions are evaluated against the state of one path, its names, objects and values. A call is followed into the function's body, taken from its effect summary when a limit stops it, or treated as code not followed. Libraries are known from typeshed's stubs and from declared modules. When every module has run, tests are run and checks across modules are made. The results are diagnostics, printed in full, concise or JSON form, and the signatures of the functions.</desc>
<style>
.arch-box { fill: var(--sl-color-gray-6); stroke: var(--sl-color-gray-4); stroke-width: 1; }
.arch-crate { fill: var(--sl-color-accent-low); stroke: var(--sl-color-accent); stroke-width: 1; }
.arch-area { fill: none; stroke: var(--sl-color-accent); stroke-width: 1; stroke-dasharray: 5 4; }
.arch-title { fill: var(--sl-color-white); font-size: 14px; font-weight: 600; font-family: inherit; }
.arch-label { fill: var(--sl-color-accent-high); font-size: 14px; font-weight: 700; font-family: inherit; }
.arch-sub { fill: var(--sl-color-gray-2); font-size: 12px; font-family: inherit; }
.arch-edge { stroke: var(--sl-color-gray-3); stroke-width: 1.5; fill: none; }
.arch-head { fill: var(--sl-color-gray-3); }
</style>
<defs>
<marker id="arch-arrow" viewBox="0 0 8 8" refX="8" refY="4" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
<path d="M0,0 L8,4 L0,8 z" class="arch-head" />
</marker>
</defs>
<rect x="20" y="20" width="180" height="54" rx="6" class="arch-box" />
<text x="110" y="43" text-anchor="middle" class="arch-title">Python files</text>
<text x="110" y="62" text-anchor="middle" class="arch-sub">paths and options</text>
<rect x="270" y="20" width="180" height="54" rx="6" class="arch-crate" />
<text x="360" y="43" text-anchor="middle" class="arch-title">cli</text>
<text x="360" y="62" text-anchor="middle" class="arch-sub">finds the files, runs a check</text>
<rect x="520" y="20" width="180" height="54" rx="6" class="arch-crate" />
<text x="610" y="43" text-anchor="middle" class="arch-title">hir</text>
<text x="610" y="62" text-anchor="middle" class="arch-sub">parses, lowers to HIR</text>
<line x1="200" y1="47" x2="268" y2="47" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="450" y1="47" x2="518" y2="47" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="610" y1="74" x2="610" y2="108" class="arch-edge" marker-end="url(#arch-arrow)" />
<rect x="20" y="110" width="680" height="350" rx="8" class="arch-area" />
<text x="36" y="132" class="arch-label">tycheck</text>
<rect x="40" y="145" width="300" height="50" rx="6" class="arch-box" />
<text x="190" y="166" text-anchor="middle" class="arch-title">Run each module where it is imported</text>
<text x="190" y="184" text-anchor="middle" class="arch-sub">imports.rs · project.rs</text>
<rect x="380" y="145" width="300" height="50" rx="6" class="arch-box" />
<text x="530" y="166" text-anchor="middle" class="arch-title">When every module has run</text>
<text x="530" y="184" text-anchor="middle" class="arch-sub">tests · released functions · checks across modules</text>
<line x1="340" y1="170" x2="378" y2="170" class="arch-edge" marker-end="url(#arch-arrow)" />
<rect x="40" y="225" width="300" height="50" rx="6" class="arch-box" />
<text x="190" y="246" text-anchor="middle" class="arch-title">Evaluate statements and expressions</text>
<text x="190" y="264" text-anchor="middle" class="arch-sub">infer.rs · flow.rs · ops.rs · collections.rs</text>
<rect x="380" y="225" width="300" height="50" rx="6" class="arch-box" />
<text x="530" y="246" text-anchor="middle" class="arch-title">The state of one path</text>
<text x="530" y="264" text-anchor="middle" class="arch-sub">Scope (names) · Heap (objects) · Ty (values)</text>
<line x1="342" y1="250" x2="378" y2="250" class="arch-edge" marker-start="url(#arch-arrow)" marker-end="url(#arch-arrow)" />
<line x1="190" y1="195" x2="190" y2="223" class="arch-edge" marker-end="url(#arch-arrow)" />
<rect x="40" y="305" width="300" height="50" rx="6" class="arch-box" />
<text x="190" y="326" text-anchor="middle" class="arch-title">Calls</text>
<text x="190" y="344" text-anchor="middle" class="arch-sub">call.rs</text>
<rect x="380" y="305" width="300" height="50" rx="6" class="arch-box" />
<text x="530" y="326" text-anchor="middle" class="arch-title">What is known of libraries</text>
<text x="530" y="344" text-anchor="middle" class="arch-sub">library/ · typeshed stubs (stubs.rs)</text>
<line x1="190" y1="275" x2="190" y2="303" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="340" y1="330" x2="378" y2="330" class="arch-edge" marker-end="url(#arch-arrow)" />
<rect x="40" y="385" width="200" height="55" rx="6" class="arch-box" />
<text x="140" y="407" text-anchor="middle" class="arch-title">Followed</text>
<text x="140" y="426" text-anchor="middle" class="arch-sub">its body evaluated · remember.rs</text>
<rect x="260" y="385" width="200" height="55" rx="6" class="arch-box" />
<text x="360" y="407" text-anchor="middle" class="arch-title">Stopped by a limit</text>
<text x="360" y="426" text-anchor="middle" class="arch-sub">its effect summary · summary/</text>
<rect x="480" y="385" width="200" height="55" rx="6" class="arch-box" />
<text x="580" y="407" text-anchor="middle" class="arch-title">Not followed</text>
<text x="580" y="426" text-anchor="middle" class="arch-sub">one contract · unseen.rs</text>
<line x1="170" y1="355" x2="145" y2="383" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="210" y1="355" x2="340" y2="383" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="250" y1="355" x2="560" y2="383" class="arch-edge" marker-end="url(#arch-arrow)" />
<path d="M40,412 C28,412 28,250 38,250" class="arch-edge" marker-end="url(#arch-arrow)" />
<rect x="20" y="490" width="330" height="54" rx="6" class="arch-crate" />
<text x="185" y="513" text-anchor="middle" class="arch-title">diagnostics</text>
<text x="185" y="532" text-anchor="middle" class="arch-sub">errors and warnings: full, concise, JSON</text>
<rect x="370" y="490" width="330" height="54" rx="6" class="arch-box" />
<text x="535" y="513" text-anchor="middle" class="arch-title">signatures</text>
<text x="535" y="532" text-anchor="middle" class="arch-sub">what each function takes and returns</text>
<line x1="185" y1="460" x2="185" y2="488" class="arch-edge" marker-end="url(#arch-arrow)" />
<line x1="535" y1="460" x2="535" y2="488" class="arch-edge" marker-end="url(#arch-arrow)" />
</svg>
<figcaption>Crates are shaded; the dashed outline is the <code>tycheck</code> crate. A followed call's body is evaluated like any other code, which is the arrow back up.</figcaption>
</figure>

**`cli`** finds the `.py` files under the paths given, reads them, and hands them to `tycheck`
as one project (`check_project_for`), with the version of Python the code is to run on. It
prints what comes back through `diagnostics`, and for `duckproof signatures` prints the
signatures instead.

**`hir`** parses each file with Ruff's parser, forked in `crates/ruff_python_parser` with a
Python 2 mode for files that do not parse as Python 3, and lowers the syntax tree to a smaller
tree whose expressions live in an arena (`ExprId`). With it come facts about each module that
the evaluation asks for again and again: the names it binds and rebinds, the attributes it
assigns, what each module-level statement may assign, its imports, and the steps it certainly
takes as it is imported (used to check the order modules are imported in). What is not modelled
lowers to an `Unsupported` node, evaluated as `Unknown`.

**`tycheck`** works out module names from paths (`ProjectIndex`), and runs the files nothing
in the project imports first, each a program of its own; a module of the project runs where it
is first imported, as Python runs it. Then come the parts of the evaluation below. What it
reports goes back as diagnostics, one list per file, with the signature it inferred for every
function and method.

**`diagnostics`** is the model of a finding shared by every crate (a code, a severity, a span,
labels and notes), and its three renderings: full, with source snippets, for a terminal;
concise, one line each; and JSON.

## Inside the evaluation

### Values

A value (`Ty`) is a value written out (`Literal[3]`, `int`, `str`, `None`, a tuple), a reference
to an object in the store, a function or class of the project or of the standard library, one of
several values (a union), a value declared by an annotation or stub and taken on trust, or
`Unknown`. `Unknown` is either a value from outside, about which nothing is said, or a value the
checker lost exactly but which may still be one of some objects it knows (a *lost* value, a
union of those objects and `Unknown`); what is done through a lost value is done to those
objects, and nothing is reported of it. A parameter not handed a value collects what its uses
require of it (a *duck constraint*), and calls are checked against that.

### The state of a path

Each control-flow path has its own state (`Scope`): the frames of names it can see, the
modules' names, what closures keep, and the store of objects (`Heap`). Every instance, list,
set and dict is one slot in the store, so two names for one object see the same changes. A
branch copies the state and each side changes its own copy; where the paths meet, the copies
are joined (`Scope::merge`). Copying is cheap however much the state holds: the store's slots
are in a tree that copies share and that is changed in place only where one copy holds it, the
large parts of types (an object's attributes, a dict's entries) are shared between copies, and
each store remembers which slots it wrote, so a join looks only at what either side changed.

### Flow

Statements run in order. A condition whose value is known takes one branch; otherwise both are
taken, each with what the condition tells it (`isinstance`, `is None`, `hasattr`), and joined.
A loop runs until its state stops changing (8 passes at most; one that has not settled gives up
on what it could change), or item by item when what it goes through is known item by item (up
to 64). `try`, `with` and `finally` are followed from every way into them.

### Calls

A call of a function or class of the project is **followed**: the body is evaluated with the
arguments the call gives, from the caller's state, and what it returns and does are what the
call returns and does. A call of one of several callees calls each from the same state and joins
what they leave. A call made again with the same arguments, from a state the same in everything
the first call read, is taken from what that call did (`infer/remember.rs`).

Following has limits, so that evaluation ends:

| Limit | Value |
| ----- | ----- |
| Calls followed inside each other | 32 deep |
| Calls of one function inside each other | 8 |
| Statements for a call made from code that is not itself in a call | 10,000 |
| Statements for a module-level statement | 2,000,000 |
| Statements for a test class's `setUp`, and for each test | 200,000 and 10,000 |
| Callees of one call taken in turn | 8 |

A call that a limit stops, or whose budget runs out, is put back as it was and **taken from the
function's effect summary** instead (`infer/summary.rs`): what the body may do, worked out once
for any arguments, to *places* (what a parameter was handed, a name outside it, what a call it
makes returns), applied to what the call was handed (`infer/summary/apply.rs`). Effects are
applied as things that *may* happen, so they never claim more than following would have.

Code the checker does **not follow** at all (a call of the standard library, `exec`, a function
handed to something that may call it later) is held to one contract, written at the top of
`infer/unseen.rs`, which every part of the checker goes through: it may do anything to what it
can reach, and nothing else. What it is handed escapes, and is forgotten; a function it is
handed may run at any time from then on; a module namespace it is given may have any of its
names rebound.

### Definitions

Each function body is also checked on its own where it is defined, from a copy of the state in
which the names it can see hold only their types (it runs later, when they may hold something
else). A dict, list or set bound once at module level that nothing in the project changes keeps
what it holds (`hir::Module::only_read`, `TyCheck::unchanged_collections`). The copy is thrown
away. What remains is what the body requires of its parameters, what
it returns, and a body that fails for every call is reported there.

### Libraries

What the checker knows of the standard library comes from typeshed's stubs, built into the
binary (`crates/tycheck/typeshed/`, read by `stubs.rs`): which names a module has, the
signatures of its functions, what objects of its classes have. What a stub leaves out is in
`crates/tycheck/recorded/stdlib.txt`, the names found in the interpreters themselves, so that one
no version of CPython has is an error and not a warning. Where a stub says too little,
`infer/library/` declares what a function does with what it is given, one Rust module per Python
module (`builtins`, `functools`, `unittest`, `copy`, `importlib`, `sys`, ...): return this
argument, call that one, keep it, hand it on. What such a function makes to be called later
(`functools.lru_cache(maxsize=32)`, `unittest.skipIf(condition, reason)`) is a value of its own
(`Ty::Made`), the function and the arguments it was given, so it does what is declared wherever
it is called from. A function with nothing declared is code not followed.

### Modules, tests and the whole program

Each file nothing imports is a program of its own: what it changed of the modules it imported
is forgotten before the next one runs. A module runs in the first program that imports it, and
its record (`ModuleRun`) is done again where a later one does; where the body wrote into an
object that the earlier program knew nothing of and this one knows, or into one this program
has changed otherwise (which doing the record again gives up on, `Heap::redo_gives_up`), or,
for a run that imported a module by a name not known or made names assignable on any class,
where an object it read that held something not known is found otherwise here (`ReadPath`,
`TyCheck::read_differs_here`), it runs again instead (`TyCheck::run_here_again`), with the modules that hold what the earlier run made. When a module has run, its test classes' tests run as
unittest would run them, each from the state the module left. Functions that unittest, or a
library, calls only once every module is imported are released then. Last come the checks that
need the whole project: names read that nothing binds, and circular imports that fail
(`infer/load_order.rs`).

### Lints

Once inference is done, what it found is handed over as an `Analysis` (`analysis.rs`), which can be
read and not changed. The `checker` crate runs its lints over it (`crates/checker/src/lints/`):
attributes a method reads that nothing sets, private ones set that nothing reads, and coroutines
nothing awaits. A lint that
depends on the path the code takes is reported by inference instead, where that is known.

### Findings

A finding is reported where an operation fails on the values found: an error if it fails on
every path to it and for every value, with nothing unknown or declared involved; a warning
otherwise. A failure inside a followed call is reported at the call. With `--why`, the store
also records why each object was given up on, for `reveal_type` to say (`infer/why.rs`).

## Where to go next

- [Layout](../layout/): the crates, and where to add support for a construct.
- [Testing](../testing/): snapshot tests, the check against Python, and the mutation runs.
- [Performance](../performance/): where the time goes, and what was learned making it faster.
- [Known hazards](../hazards/): where the checker gave a confidently wrong answer, and what it
  does now.
