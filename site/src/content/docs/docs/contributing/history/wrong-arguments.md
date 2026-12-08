---
title: "Wrong arguments"
description: "The swapped and None arguments no tool caught, sorted by why, and the round on functions as values and calls of a function in its own body."
---

## What the wrong arguments left are

After the rounds on peewee's models, 142 of the mutants that swap a call's first two
arguments, or pass `None` for the first, were caught by nothing, run each with its file alone:

| Project | Swapped | `None` |
| ------- | ------- | ------ |
| toolz   | 13      | 21     |
| peewee  | 17      | 21     |
| bottle  | 24      | 21     |
| Flask   | 17      | 8      |

Most cannot be told from types:

- **Both arguments are of a kind**: two strings (bottle's `touni(source, 'latin1')`,
  `write_code(comment, line)`), two byte strings, two queries. Nothing goes wrong that a type
  shows, or what goes wrong is a value: `open('rb', filename)` fails on the mode.
- **The callee is not the project's** (`utcfromtimestamp(None)`, `start_response`), or is a
  class whose constructor keeps what it is given.
- **What is passed is kept, and used later**: `CommaNodeList(None)` keeps `None` as its nodes,
  and fails only when the query is rendered. Of the `None` mutants whose callee is a function
  of the project's, its first parameter requires nothing in most: it is kept in an attribute,
  or handed on. Catching these needs what an object's attributes must be, checked where they
  are set.

## Functions as values, and calls of a function in its own body

- **A function of the project's has no attribute nothing gives it.** It has what every
  function has, and an attribute only if something in the project assigns that name on an
  object other than `self`, or it was handed to code not followed. Passing one where an object
  with `pop` is needed (`_get_factory(kwargs, merge)` for `_get_factory(merge, kwargs)`) is an
  error, as passing a number is. Python 2's `func_*` attributes are not said of.
- **A function's own name, in its body, is the function**, unless it is decorated or the name
  is bound again: `merge` passed to `_get_factory` from within `merge`.
- **A call of a function in its own body is checked once the body is**, against what the
  finished function requires, as a call of a function defined further down is: `split(None)`
  in `split`, where `split` requires `__len__`.
- **A generator calling itself**, or any call that makes a generator and is checked so, says
  what the generator requires, as a warning: it fails once the generator is gone through.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 9 (5)   |
| After                    | 183 (119) | 178 (99) | 156 (66) | 168 (79) | 9 (5)   |

Three of toolz's `_get_factory` swaps are now errors, and two `None`s passed to a sorted
merge calling itself are warnings. The yardsticks report the same as before, in 13 seconds.
