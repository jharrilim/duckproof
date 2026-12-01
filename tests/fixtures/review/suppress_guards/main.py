# hir/src/names.rs leaves alone a read of a name, or `from module import name`, inside a
# `try` that catches NameError / ImportError, but not inside `with contextlib.suppress(...)`,
# which infer/flow.rs `named_for_catching` already treats as catching what its body raises.
#
# was: error[import::missing-name] at line 12 (`app.plug` does not define `extra`);
#          error[name::undefined] at line 15 (`maybe_defined`).
# Python:  runs without raising; prints "plug".
from contextlib import suppress
from app import plug

with suppress(ImportError):
    from app.plug import extra          # optional feature

with suppress(NameError):
    print(maybe_defined)                # defined by some deployments' startup code

print(plug.NAME)
