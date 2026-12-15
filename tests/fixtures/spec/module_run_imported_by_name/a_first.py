# A program of its own whose settings come from the module the environment names, read before
# `loader.py` runs: the storage it imports here is not known, so it may be any module of the
# project, `a_extension.py` among them.
from config import settings

settings.storage
import loader
