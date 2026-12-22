---
title: Scopes and aliases
description: Scopes, objects held by reference, and code that is not evaluated.
---

A nested function resolves names in the function around it as that function is when the call
happens, `global` and `nonlocal` assign where they say, and a class body's names are not visible
from its methods. Inferring a definition does not run it: nothing its body does is taken to have
happened, and the body is not assumed to see the values the variables around it hold right now.

When several files are checked together, the ones no other file imports are run first, and each
of the others is run where it is first imported, in the state its importer has made by then. A
file no other imports is a program of its own (reference 9.1), so what its own code does (its top
level, its `if __name__ == "__main__":` block, the calls they make) is put back before the next
one runs. So is a file that others import but that may be run as the program too
(`python -m package.module`): its `if __name__ == "__main__":` block is gone through on its own
once every program has run, from the state the file's body left, and what it does is put back: an object it changed is again as importing the modules left it. So is one that importing
a module changed: each program imports its modules afresh (5.3.1), and a later one that imports
a module that has run, which is not run again, has what its body did done again where it imports
it, along with what the modules it imported first did. An object found as the body found it
becomes as the body left it; one the program has changed otherwise is not known from there on,
since what the body does to it then is not known. The same goes for what the body wrote on classes
other modules made. A module's body is taken to do the same in every program. A module that may be imported unseen (by a name not known, or in code not followed) may
do again what it did: what it changed is then not known. A module imported by a name not known may
also be such a file, run again: what it changed is then not known. Or it may be one that has run in
no program yet: each of those is run there first, as importing it would run it, from the state the
program is in, to find what it changes. Nothing is reported from that run, which happens only if
the name is its own; the module runs again where it is imported by its name, or as a program of its
own. After an import by a name not known, what any module may change is not known, and what none of
them changes is as it was. What a program does to a function or a class that is not followed
(hands it to code not followed, renames it, gives it attributes under names not known) lasts as
long as the program too: the next starts with each as its module's body left it, and what a module
it imports did to them as it ran is done again where it imports it. So with what closures close
over: the next program finds it as the body of the module that made them left it.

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
name it has, and a collection may hold anything. Its methods are taken to be its class's still, but
that is no longer proven, since the code may have put something else under the name: what is found
through them is a warning. So it is after `setattr` with a name that is not known.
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
