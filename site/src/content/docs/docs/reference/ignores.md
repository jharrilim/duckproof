---
title: Ignore comments
description: Leave one finding out, on one line, with the reason why.
---

A comment can ask for a finding on its line not to be reported:

```python
shell = get_ipython()  # duckproof: ignore[name::undefined] IPython provides it
```

It names the rule and says why, and needs both. Several rules are separated by commas:
`ignore[type::arity, type::may-fail]`.

This works for errors too, which no [setting](../settings/) turns off. It is for where duckproof is
wrong, or where the code fails on purpose, as in a test of what is raised. An error that is neither
is a bug to fix.

## What it covers

Only what is reported on the comment's own line, by the rules it names. Where the code reported
goes on over several lines, the comment can be on the first or the last of them:

```python
connect(
    host,
)  # duckproof: ignore[type::missing-argument] shows what is raised
```

It changes only what is reported. What is inferred, and what else is found, is the same with or
without it. The last line of the output says how many findings were ignored.

## When it is reported itself

- `ignore::unused`: a rule it names reports nothing there, so it, or that rule in it, can go.
- `ignore::invalid`: it names no rule, or one that does not exist, or does not say why. It then
  ignores nothing.

Both are lints, which can be [set](../settings/) to `"error"` to keep the comments up to date, or to
`"off"`. Neither can be ignored by a comment.

`# type: ignore` and `# noqa` are for other tools, and mean nothing to duckproof.
