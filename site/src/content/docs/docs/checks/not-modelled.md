---
title: What is not modelled
description: Statements the checker does not model, and what it forgets after them.
---

`match`, `del`, `async` statements and the like still run, so everything such a statement may
rebind, or whose attributes or items it may assign, becomes `Unknown` afterwards. If it can run code
(it contains a call or a definition), so does every object it reads, a class included: what the
class has is not known anywhere afterwards. Unpacking into nested tuples
(`for i, (key, value) in enumerate(pairs)`), `a = b = v`, `assert` (code after it sees its test
hold, as Python runs without `-O`) and a loop's `else` are modelled.
