# A module first imported on one branch of an `if` has run on that path only. On the other
# path, the later unconditional `import settings` runs it for the first time. duckproof keeps
# whether a module has run (`states`, infer.rs) for the whole program, not per path, and the
# module's variables as the branch that ran it left them, so after the `if` the module is
# taken to have run on every path, with what that branch did to it.
#
# was: reveal_type `None` at line 17, error[type::missing-attribute] at line 18
#          ("`None` has no attribute `connect`").
# Python:  (run without --test) reveals a Database and prints "connected".
import sys

if "--test" in sys.argv:
    import settings
    settings.DATABASE = None        # tests run without a database

import settings
reveal_type(settings.DATABASE)      # None (Python: Database)
print(settings.DATABASE.connect())  # error (Python: connected)
