# `d.keys()`, `d.values()` and `d.items()` are given as new lists holding what the dict holds at
# that moment. In Python they are live views (and not lists).
import sys
from collections.abc import Set

handlers = {"default": None}
current = handlers.values()
reveal_type(current)                  # pycheck: `list[None]`.  Python: dict_values, a view
handlers["default"] = sys             # the view sees this
for handler in current:
    reveal_type(handler)              # pycheck: `None`.  Python: module
    handler.argv                      # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine


def common(names: Set):
    return names


common({"a": 1}.keys())               # pycheck: warning[type::annotation] `list[Literal["a"]]` is passed as `names`, which is declared `Set`.  Python: a keys view IS a collections.abc.Set
