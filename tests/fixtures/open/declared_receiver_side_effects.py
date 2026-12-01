# A method called on a DECLARED object is followed into the declared class's method, and what that
# method does to other state is taken as certain. The object may be an instance of a subclass
# that overrides the method (which fits the annotation), so this rests on the annotation, but the
# statements that follow report ERRORS and reveal types without the declared note.
import sys

LOG = sys


class Session:
    def close(self):
        global LOG
        LOG = None

    def release(self, pool):
        pool.owner = None


class KeepAlive(Session):
    def close(self):
        pass

    def release(self, pool):
        pass


def current(depth=3) -> Session:
    if depth == 0:
        return KeepAlive()            # a subclass instance: the annotation is true
    return current(depth - 1)         # recursion: past three levels the call gives the declared `Session`


class Pool:
    pass


session = current(5)
session.close()
reveal_type(LOG)                      # pycheck: `None`, no declared note.  Python: module
LOG.argv                              # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine

pool = Pool()
pool.owner = sys
session.release(pool)
reveal_type(pool.owner)               # pycheck: `None`, no declared note.  Python: module
pool.owner.argv                       # pycheck: error[type::missing-attribute].  Python: fine
