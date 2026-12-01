# A star import brings in what the module's `__all__` lists, importing submodules and asking
# a module `__getattr__` for names the module does not bind. infer/names.rs `star_names`
# takes the module's own bindings (`module_names`) instead, and ignores `__all__`.
#
# was: error[name::undefined] at line 10 (`circle`, `square`) and line 11 (`heavy`).
# Python:  prints "3 4" and "loaded lazily".
from shapes import *
from lazy import *

print(circle.area(1), square.area(2))
print(heavy)
