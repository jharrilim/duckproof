---
title: What is not modelled
description: Statements the checker does not model, and what it forgets after them.
---

`match`, `async for`, `async with`, `except*` and a starred target in a `with` are not modelled. They
still run, so everything such a statement may rebind, or whose attributes or items it may assign, becomes `Unknown` afterwards. If it can run code
(it contains a call or a definition), so does every object it reads, a class included: what the
class has is not known anywhere afterwards. Every other statement is modelled, some
only in part: [Language features](../../coverage/language/) says how far for each.
