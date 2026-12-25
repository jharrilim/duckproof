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

Inside the function, a parameter is what its annotation says, and a test narrows it:

```python
def send(writer: asyncio.StreamWriter, name: str | None) -> None:
    writer.wrte(b"hello")     # warning: `asyncio.streams.StreamWriter` has no attribute `wrte`
    writer.drain()            # warning: the coroutine `drain` makes is never awaited
    double(name)              # warning: `str | None` cannot be passed as `n`: no `__mul__` when it is `None`
```

In a method, `self` is an object of the class, so an attribute holds what the class declares: with
`name: T`, or by only ever giving it what an annotated parameter was given:

```python
class Session:
    def __init__(self, writer: asyncio.StreamWriter) -> None:
        self.writer = writer

    async def close(self) -> None:
        self.writer.drain()   # warning: the coroutine `drain` makes is never awaited
```

No annotation is needed where what the methods give an attribute can be worked out. It holds one
of the things they give it:

```python
class Client:
    def __init__(self):
        self.ready = asyncio.Event()
        self.waiting = []

    async def start(self, name):
        self.ready.wait()                # warning: the coroutine `wait` makes is never awaited
        self.waiting.append(name, 1)     # warning: it takes at most 1 positional argument(s), but 2 were given
```

What a list, set or dict kept so has in it is not said.

What the body needs of the argument, whatever is declared, is still worked out without the
annotation, so a call that is certain to fail is still an error.

A line marked `# type: ignore` has no such warning; see
[Ignore comments](../../reference/ignores/#-type-ignore).

`signatures` shows annotations as written. A call the checker follows gives what the body
returns, and what the function is declared to return where that cannot be worked out; one it does
not follow gives what is declared. So does reading a property. Errors stay what
can be proven, so `check` exits with 1 only for those.
