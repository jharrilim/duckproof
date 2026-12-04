---
title: Scopes and aliases
description: Scopes, objects held by reference, and code that is not evaluated.
---

A nested function resolves names in the function around it as that function is when the call
happens, `global` and `nonlocal` assign where they say, and a class body's names are not visible
from its methods. Inferring a definition does not run it: nothing its body does is taken to have
happened, and the body is not assumed to see the values the variables around it hold right now.

When several files are checked together, the ones no other file imports are run first, and each
of the others is run where it is first imported, in the state its importer has made by then.

An instance, list, set or dict is held by reference: what it contains is kept in one place, so two
names for one object change together:

```python
a = Box(1)
b = a
b.v = "changed"
reveal_type(a.v)             # Literal["changed"]
```

Another name for a parameter stands for it while the function is inferred, so how the body uses
that name is what callers must provide, and testing it narrows the parameter:

```python
def label(item):             # (item: None | Protocol[name]) -> Unknown
    current = item
    if current is None:
        return None
    return current.name
```

Once either name is assigned something else, or two paths join that disagree, they are two
variables again.

When an object is handed to code the checker does not evaluate (an imported function, a decorated
one, a generator), that code may do anything to it, so an instance becomes `Unknown` under every
name it has, and a collection may hold anything.
A short list of builtins such as `print` and `len` is known to leave their arguments alone.

A function can be handed over too: by a decorator, by passing it to such code, or as a method of an
object passed to it. It may then run at any time, so every outer name its body reaches is treated
as volatile, and what such a name holds is never known:

```python
@app.route("/")
def index():
    cache.hits += 1

cache = Cache()
reveal_type(cache)           # Unknown: `index` may run, and change it, at any point
```
