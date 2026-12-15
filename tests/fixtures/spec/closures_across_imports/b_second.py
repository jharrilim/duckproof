# Another, which imports by a name not known and leaves what `makers` made alone.
import importlib
import os

import makers  # noqa: F401

importlib.import_module(os.environ.get("SETTINGS", "nothing"))
