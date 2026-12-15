import sys

import shared

shared.count = 1
shared.Log.ran = 2
shared.box["k"] = 3
if len(sys.argv) > 0:
    raise ValueError("half way")
shared.count = 9
shared.Log.ran = 9
shared.box["k"] = 9
