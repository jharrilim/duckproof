---
title: Type annotations
description: Annotations are taken on trust, and what rests on them is a warning.
---

An annotation is taken on trust, and what rests on it is labelled. Python does not enforce
annotations, so an argument that does not fit one is a warning ([`type::annotation`](../../reference/diagnostics/#typeannotation)), not an
error, and so is anything worked out from a declared type:

```python
def double(n: int) -> int:
    return n * 2

double("ab")                  # warning: `Literal["ab"]` is passed as `n`, which is declared `int`
double(None)                  # error: it does not define `__mul__` (the body proves this one)
```

A function whose body is `...` and that declares what it returns is a declaration: calling it
gives the declared type, and an instance it gives has the attributes its class declares.

```python
class Car:
    wheels: int

def load(path: str) -> Car: ...

reveal_type(load("a").wheels)   # int (declared)
```

`signatures` shows annotations as written. A call the checker follows gives what the body
returns; one it does not follow gives what the function is declared to return. Errors stay what
can be proven, so `check` exits with 1 only for those.
