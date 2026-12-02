# Run first, this imports `base` before `features`: fine.
import ordered.base
import safe.b

print(ordered.base.Connection, safe.b.late())
