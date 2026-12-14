# Reading a module's attribute under a name not known (3.3.2, 5.4.4): a module's attributes are
# the names in its namespace, so `getattr(module, name)` may be any of them, and what it gives
# may be called or changed from then on: a function that changes what the module holds, a
# class whose `__init__` counts. A read does not rebind the module's names: one that holds a
# value of its own (a string) still holds it. The same for a package's submodules, and with a
# default.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
import sys

import counters
import pkg
import pkg.inner

name = os.environ.get("FUNCTION", "bump")
getattr(counters, name)()
reveal_type(counters.count[0])  # expect: Literal[1]
reveal_type(counters.label)  # expect: Literal["counters"]

getattr(counters, os.environ.get("CLASS", "Tally"))()
reveal_type(counters.Tally.total)  # expect: Literal[1]

found = getattr(sys.modules["counters"], os.environ.get("NAME", "seen"), None)
if isinstance(found, dict):
    found["calls"] = 2
reveal_type(counters.seen["calls"])  # expect: Literal[2]

getattr(pkg, os.environ.get("SUBMODULE", "inner")).hit()
reveal_type(pkg.inner.hits[0])  # expect: Literal[1]
reveal_type(pkg.inner.__name__)  # expect: Literal["pkg.inner"]
