import os

from pkg import run                     # brought into the package by its star import
from pkg import helpers                 # a submodule
from pkg.core import _private, configured
from pkg.core import rnu                # error: misspelled
from pkg.lazy import anything
from os.path import nothing_here        # warning: the standard library's stub for `os.path` has no such name

try:
    from pkg.core import optional       # a `try` that catches a failed import may expect it
except ImportError:
    optional = None

print(run(), helpers.tidy(" x "), _private(), anything, optional, os.sep)

# Attributes of a module of the project.
import pkg.core
import pkg.lazy

pkg.core.extra = 1                      # given from outside: not known to lack it
print(pkg.core.run(), pkg.core.extra, pkg.helpers.tidy(" y "), pkg.lazy.whatever)
pkg.core.rnu()                          # error: misspelled

import pkg.versioned

print(pkg.versioned.version)
pkg.versioned.versoin                   # error: its `__getattr__` raises for any name but `version`
