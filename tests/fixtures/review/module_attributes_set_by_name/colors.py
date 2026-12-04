import sys

_this = sys.modules[__name__]
for _n in ("RED", "GREEN"):
    setattr(_this, _n, _n.lower())

# The same module reads its own names: each is `name::undefined` to duckproof.
sys.modules[__name__].VERSION = "1.0"
print(RED, GREEN, VERSION)
