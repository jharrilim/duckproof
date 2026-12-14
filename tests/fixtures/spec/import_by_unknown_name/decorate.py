# Renames a function, and gives a class an attribute under a name not known, as it is imported.
import functools
import os

from registry import Sized, greet

functools.wraps(len)(greet)
setattr(Sized, os.environ.get("ATTRIBUTE", "size"), 5)
