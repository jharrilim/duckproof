---
title: "Coverage"
description: "Which Python features, checks and kinds of code duckproof handles, and how far."
---

Which parts of Python duckproof follows, which checks it makes, and how far each goes, so you can
tell whether it will notice a mistake in the code you have.

**Status:** `Yes` is followed. `Partial` is followed within the limits in the notes. `No` is not
followed.

What is not followed is `Unknown`, which is compatible with everything: a `No` means a mistake
there is not reported, not that code using the feature is reported wrongly. Rows marked
**Hazard** are the exceptions, places where the checker can reason from something false; they
are collected under [Known hazards](hazards/).

## The pages

- [Language features](language/): statements, expressions, functions and calls, classes, values
  and collections, narrowing, and modules and builtins.
- [Inference and checks](checking/): how objects are tracked, type annotations, duck
  constraints, and every check, with what it reports.
- [Beside ruff and pyright](comparison/): the same mistakes given to ruff and pyright, and what
  pyright reports on code that works.
- [Known hazards](hazards/): where the checker gave a confidently wrong answer, and what it does
  now.
