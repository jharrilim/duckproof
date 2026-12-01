import os

from pkg import run                     # brought into the package by its star import
from pkg import helpers                 # a submodule
from pkg.core import _private, configured
from pkg.core import rnu                # error: misspelled
from pkg.lazy import anything
from os.path import nothing_here        # raises, but `os.path` is not in the project: not checked

try:
    from pkg.core import optional       # a `try` that catches a failed import may expect it
except ImportError:
    optional = None

print(run(), helpers.tidy(" x "), _private(), anything, optional, os.sep)
