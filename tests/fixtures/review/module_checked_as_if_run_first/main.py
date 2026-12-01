# The program: `python main.py` runs without raising.
import sys

import settings

settings.backend = sys                # configure first ...
import handlers                       # ... then import the module that uses it at import time

print(handlers.describe())
