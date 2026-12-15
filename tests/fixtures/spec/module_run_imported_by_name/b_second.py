# Another program whose settings come from the environment, read before `user.py` runs:
# `loader.py` ran in `a_first.py` already, from what was not known there either.
from config import settings

settings.storage
import user
