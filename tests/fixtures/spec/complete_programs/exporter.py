# A program of its own (9.1): it hands functions of the registry to code not followed, which may
# call them in that program, not in another.
import json

import handoff  # noqa: F401
from registry import describe

json.dumps({}, default=describe)
