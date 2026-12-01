# A package's own submodules are names in it once imported, by whatever form of import.
from .core import *
from . import helpers

print(core.run(), helpers.tidy(""))
