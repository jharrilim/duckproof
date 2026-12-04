# Typeshed writes `-> float` where the function returns an int for int arguments (PEP 484's
# "int is acceptable where float is expected"). duckproof reveals the declared `float`
# (infer.rs `resolve_builtin`: "float" => Float), which by duckproof's own ground-truth harness
# does not admit an int, and reasons from it: `"ab" * n` gets an unsupported-operand warning.
#
# was: reveal_type `float` at line 13, `tuple[float, float, float]` at line 14;
#          warning[type::unsupported-operand] at line 16.
# Python:  11, (1, 1, 1), and "ababab...".
import colorsys
import math

n = math.sumprod([1, 2], [3, 4])
reveal_type(n)                              # float (Python: int 11)
reveal_type(colorsys.hsv_to_rgb(0, 0, 1))   # tuple[float, float, float] (Python: (1, 1, 1))
k = math.sumprod([1], [3])
print("ab" * k)                             # warning (Python: 'ababab')
