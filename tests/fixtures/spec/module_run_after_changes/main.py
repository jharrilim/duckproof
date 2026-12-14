# Each program runs the body of a module it imports in its own process (5.3.1, 9.1): here the
# registry already holds what this program put there when `models.py` runs, and its body adds
# to that, as it did to an empty one in `first.py`.
from registry import REGISTRY


class Note(object):
    pass


REGISTRY.add("note", Note)
import models

reveal_type(len(REGISTRY.models))  # expect: Literal[2]
reveal_type(REGISTRY.models["note"])  # expect: type[Note]
reveal_type(REGISTRY.models["article"] is models.Article)  # expect: Literal[True]
