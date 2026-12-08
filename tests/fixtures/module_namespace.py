# `globals()` is the module's names as a dict, whenever it is used: kept and used later, what is
# put in it under a name binds that name, what is read under one is what the name holds, and
# deleting one unbinds it. So are `vars()` at module level and `vars(module)`.
import os
import sys

namespace = globals()
level = 0
namespace["level"] = "high"
reveal_type(level)

cache = {}
namespace["cache"]["x"] = 1
reveal_type(cache["x"])

namespace["added"] = 3
reveal_type(added)


def define(name, value):
    globals()[name] = value


define("later", 5)
reveal_type(later)

for name in ["FIRST", "SECOND"]:
    globals()[name] = name.lower()
reveal_type(FIRST)

count = 1
names = vars()
names.update(count="many", extra=2)
reveal_type(count)
reveal_type(extra)

reveal_type(namespace.get("count"))
reveal_type(namespace.get("__spec__") is None)

this = sys.modules[__name__]
vars(this)["level"] = 4
reveal_type(level)

# Put in under a name not known, it may be any name's: each holds what it did, or that.
known = 1
key = os.environ.get("DUCKPROOF_FIXTURE_UNSET", "known")
namespace[key] = "set"
reveal_type(known)

# What it holds, gone through, may be changed through there: here, by the copy.
items = [1]
copied = {**namespace}
copied["items"].append(2)
reveal_type(items)
