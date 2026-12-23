---
name: root-in-the-language
description: How to work on duckproof gaps found by mutant runs, yardsticks or real-code probes (django, peewee, ansible, conduit, the `.objects` chain): name the Python feature the gap is in, as the language reference defines it, sweep that feature with conformance cases in tests/fixtures/spec, and fix it where the checker's architecture handles that feature, rather than patching the case found. Use this whenever a mutant is lost or not caught, a yardstick finding appears or disappears, a reveal is `Unknown` where Python determines more, a probe stops at some line of a library, or the user asks to look into, diagnose, plan or fix any of these, even if they only name the mutant, the file or the line.
---

# Root the work in the language

Mutants, yardsticks and probes of real code are how gaps are *found*. They decide what to work on
next. They are not what the work is *about*. Each gap is a place where the checker does not follow
some rule of how Python runs, so the unit of work is that rule. A fix that makes one mutant or one
line come out right, without the rule, tends to break on the next program that uses the rule a
little differently, and the snapshots and mutant counts will not show that it did.

This came out of the django chain. Every link there (a function's `__name__`, writing through
`obj.__dict__`, `getattr` with a default, `hasattr` on builtin values, imports inside function
bodies) was a general gap in Python semantics. Fixing the single case had left neighbouring cases
wrong: the docs even claimed `getattr` with a default worked for names held in variables when it
did not. Sweeping the whole area against the reference found three soundness bugs nothing else had.

## 1. Name the feature, in words, before touching code

Say to the user which part of Python governs what the program does there, and what the rule is,
in a sentence or two. Point at its place: a section of the
[language reference](https://docs.python.org/3/reference/) (3.3.2 attribute access, 3.3.3 class
creation, 4.2 naming and binding, 5 the import system, 7/8 statements), the data model, or a
builtin's documented behaviour.

> The program reads `getattr(cls, self.attname, None)`. Python's rule: `getattr` with a default
> looks the name up as `cls.<name>` would, and gives the default only on `AttributeError`; the name
> can be any string expression.

Then say how the checker departs from it. Tell apart:

- **A feature not modelled**: the checker has no notion of the rule (it treats the call as code
  not followed).
- **A feature modelled for some forms only**: the rule is followed when written one way (a string
  literal) but not another (a variable holding a known string).
- **An interaction with one of the checker's own approximations**: the rule is modelled, but
  something that has no counterpart in Python gets in the way: effect summaries used when a call
  is not followed, budgets that put a call back, loop passes, checking a function's definition on
  its own (forgetting mode), the pristine module snapshot. These do not show up in a test of the
  feature alone, which is why real code finds them.

The `--why` flag on `duckproof check`, and debug builds in a separate target directory, are how to
find which of these it is. Do not settle on a fix until the departure is named.

## 2. Sweep the feature area in tests/fixtures/spec

`tests/spec.rs` measures conformance with the reference. Its programs in `tests/fixtures/spec/`
are organized by section: a file, or a directory whose `main.py` imports the rest. Each
`reveal_type` carries what Python determines there:

```python
reveal_type(getattr(box, name, None))  # expect: Literal["box"]
```

Before fixing, add cases for the whole rule the gap is in, not only the case found: the other forms
it can be written in, the neighbouring rules the reference lists with it, and the cases where the
answer is the default, an error, or `Unknown`. If no program covers the section yet, start one and
name it after the section. Run each new program in CPython first
(`uv run --no-project python -I`) to confirm every expectation; the test also has Python confirm
them.

Run `cargo test --release --test spec`. The snapshot
(`tests/snapshots/spec__conformance_with_the_language_reference.snap`) is the conformance report:
its first line counts the cases that match, are unknown, or are known less exactly. Only a
disagreement with Python fails the test. A soundness bug found this way comes before everything
else, because one can hide many others (a read taken never to return makes the rest of a file
unreachable).

## 3. Fix it where the rule lives

Change the mechanism the rule belongs to (attribute lookup, the descriptor protocol, the import
machinery, how a definition is checked), so that every form of the rule goes through the fix. Some
signs that a change is a patch rather than a fix:

- it tests for a library name, a class name, a file, or one shape of call site;
- it covers the case found while the spec cases next to it stay wrong;
- it adds a declaration of what a library does, rather than following the library's source.
  Builtins are declared; libraries are followed.

If the root fix is large, or the only fix available is a patch, say so and ask before going on.
Say where the fix stops, too: what it still does not look for (an `AttributeError` raised by code
not followed, say). The coverage pages in `site/src/content/docs/docs/coverage/` and the
"Conformance with the language reference" section of `contributing/testing.md` should then say
what is true, not what is hoped.

## 4. Check it

- The spec report: the cases for the feature now match, and nothing else got worse.
- `cargo test --release`, ground truth included.
- Yardsticks: no new findings. A new finding usually means older wrong knowledge was exposed: fix
  that, do not suppress the finding.
- The gate, `scripts/loop/gate.py`, before `dev` moves: tests, working code, the planted mistakes and
  instructions, all against the commit `dev` is at. It replays recorded mistakes, which takes
  minutes. No other mutant rounds (`scripts/mutation/rounds.sh`, `mutate.py`) unless the user asks
  for one: they are slow and take every core. A mistake class worth catching becomes a fixture or
  spec case, which the tests then keep.

## 5. Report in terms of the feature

When reporting back, lead with the rule and what changed about how the checker follows it. The
mutant or yardstick line is the evidence, not the headline:

> **`getattr` with a default, under a name held in a variable.** Python looks the name up as an
> attribute read would. The checker followed this only for a name written out; with a variable it
> handed the object to code not followed, which is how django's `Article` was lost. Now each known
> name is asked the same way. The spec report's `getattr` cases now all match (give the counts
> before and after).

Not:

> Fixed the mutant at peewee.py:4120 by handling `getattr` in builtins.rs.

When the user asks for a plan, the plan has the same shape: the rule, how the checker departs from
it, the spec cases to add, and where the fix goes.
