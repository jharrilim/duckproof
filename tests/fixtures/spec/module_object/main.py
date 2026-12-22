# The module object (reference 5.4.4, 3.3.2.1): what Python puts in a module's namespace before
# it runs (`__name__`, `__package__`, `__doc__`); one object per name in `sys.modules`, whichever
# name reaches it; the names it has bound so far, part way through a circular import too; and
# those its `__getattr__` answers (PEP 562), for `getattr`, `hasattr` and `from m import` too.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import cyc_a
import cyc_b
import lazymod
import once
import pkg.sub
import pkg.sub as sub
import scripted
import shared_state
from lazymod import anything

reveal_type(once.__name__)  # expect: Literal["once"]
reveal_type(once.__package__)  # expect: Literal[""]
reveal_type(once.__doc__)  # expect: None
reveal_type(pkg.__name__)  # expect: Literal["pkg"]
reveal_type(pkg.__package__)  # expect: Literal["pkg"]
reveal_type(pkg.__doc__)  # expect: Literal["A package."]
reveal_type(pkg.sub.__name__)  # expect: Literal["pkg.sub"]
reveal_type(pkg.sub.__package__)  # expect: Literal["pkg"]

reveal_type(pkg.sub is sub)  # expect: Literal[True]
reveal_type(pkg.sub == sub)  # expect: Literal[True]
reveal_type(once is pkg)  # expect: Literal[False]

reveal_type(hasattr(once, "runs"))  # expect: Literal[True]
reveal_type(hasattr(once, "missing"))  # expect: Literal[False]
reveal_type(getattr(once, "missing", None))  # expect: None
reveal_type(cyc_b.early)  # expect: Literal[1]
reveal_type(cyc_b.saw_second)  # expect: Literal[False]
reveal_type(hasattr(cyc_a, "second"))  # expect: Literal[True]

reveal_type(lazymod.real)  # expect: Literal["real"]
reveal_type(lazymod.other)  # expect: Literal["lazy other"]
reveal_type(getattr(lazymod, "later"))  # expect: Literal["lazy later"]
reveal_type(anything)  # expect: Literal["lazy anything"]
reveal_type(hasattr(lazymod, "shown"))  # expect: Literal[True]
reveal_type(hasattr(lazymod, "_hidden"))  # expect: Literal[False]

# The file given is executed as the program: its `__name__` is `"__main__"`, and its block for
# that runs. A module it imports runs as an import, where that block does not.
path = "imported"
if __name__ == "__main__":
    path = "main"
reveal_type(__name__)  # expect: Literal["__main__"]
reveal_type(path)  # expect: Literal["main"]
reveal_type(scripted.ran)  # expect: Literal["imported"]
reveal_type(scripted.__name__)  # expect: Literal["scripted"]
# A module that may also be run as the program (`python -m scripted`) is another module then,
# `__main__`: what its block does there is not done where it is imported.
reveal_type(shared_state.flag)  # expect: Literal["unset"]
