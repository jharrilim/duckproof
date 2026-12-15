# What a function closes over, across imports. A function that returns leaves its variables to
# the functions defined in it (4.2.2), and from then on only an assignment in one that declares
# the variable `nonlocal` binds it again (7.13). So a module that may have been imported, by a
# name not known, may have changed what such a variable holds, or an object one of them holds,
# and never which object a variable holds that no function declares `nonlocal`.
#
# `changes.py` calls what `makers.py` made; `a_first.py` and `b_second.py` are programs of their
# own, which Python runs apart from this one (9.1): nothing they do is seen here.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
from importlib import import_module

import makers

# --- As the body of `makers` left them, whatever the programs run before this one did.
reveal_type(makers.made())  # expect: Literal[0]
reveal_type(makers.size())  # expect: Literal[0]
reveal_type(makers.used())  # expect: Literal["new"]
reveal_type(makers.flipped())  # expect: Literal["new"]
reveal_type(makers.read_twice())  # expect: Literal["second"]
reveal_type(makers.handler())  # expect: Literal["handler"]

# --- After an import by a name not known, which may have run `changes`: here it does not.
import_module(os.environ.get("SETTINGS", "nothing"))

reveal_type(makers.read_twice())  # expect: Literal["second"]
reveal_type(makers.handler())  # expect: Literal["handler"]
reveal_type(makers.made())  # expect: Literal[0]
reveal_type(makers.size())  # expect: Literal[0]
reveal_type(makers.used())  # expect: Literal["new"]
reveal_type(makers.flipped())  # expect: Literal["new"]
reveal_type(makers.make())  # expect: Literal["widget"]
reveal_type(makers.add("main"))  # expect: Literal["items"]
reveal_type(makers.use())  # expect: Literal["nested"]
reveal_type(makers.switch.flip())  # expect: Literal["classy"]

# What this program binds itself is known again.
reveal_type(makers.used())  # expect: Literal["used"]
reveal_type(makers.flipped())  # expect: Literal["flipped"]

# --- A class is made with a value of a class given the names of `str`, which do not include
# `__set_name__` (3.3.3.6): nothing is told of the class, and it is as its body made it.
import fields  # noqa: E402

reveal_type(hasattr(type(makers.text("x")), "__set_name__"))  # expect: Literal[False]
reveal_type(fields.Key.many)  # expect: Literal[True]
reveal_type(fields.Key.__mro__[1])  # expect: type[Field]
reveal_type(fields.Key("self").to)  # expect: Literal["self"]
reveal_type(fields.Field.many)  # expect: Literal[False]

# --- Here the name not known is `changes`, and it runs.
import_module(os.environ.get("CHANGES", "changes"))

reveal_type(makers.made())  # expect: Literal[2]
reveal_type(makers.size())  # expect: Literal[2]
reveal_type(makers.handler())  # expect: Literal["handler"]
reveal_type(makers.make())  # expect: Literal["widget"]
reveal_type(makers.read_twice())  # expect: Literal["second"]
