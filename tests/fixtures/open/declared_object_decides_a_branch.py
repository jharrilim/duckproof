# A branch chosen by asking a DECLARED object (its `__bool__`, `__len__`, `__eq__`) is taken as
# certain, using the declared class's method. The object may be a subclass instance that answers
# differently. What is assigned in or after the branch carries no declared mark, so what follows
# is reported as an ERROR and revealed without the note.
import sys


class Queue:
    def __bool__(self):
        return False                  # the base queue is always empty

    def __len__(self):
        return 0


class Filled(Queue):
    def __bool__(self):
        return True

    def __len__(self):
        return 3


def current(depth=3) -> Queue:
    if depth == 0:
        return Filled()               # a subclass instance: the annotation is true
    return current(depth - 1)         # recursion: past three levels the call gives the declared `Queue`


queue = current(5)

log = sys if queue else None
reveal_type(log)                      # pycheck: `None`, no declared note.  Python: module
log.argv                              # pycheck: error[type::missing-attribute] `None` has no attribute `argv` (an error, not a warning).  Python: fine

level = 1
if queue:
    level = "high"
reveal_type(level)                    # pycheck: `Literal[1]`, no declared note.  Python: str 'high'
level + "!"                           # pycheck: error[type::unsupported-operand] (an error, not a warning).  Python: fine

worker = None
while queue:
    worker = sys
    break
reveal_type(worker)                   # pycheck: `None`, no declared note.  Python: module
worker.argv                           # pycheck: error[type::missing-attribute].  Python: fine
