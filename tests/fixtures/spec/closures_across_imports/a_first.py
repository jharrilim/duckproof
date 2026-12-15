# A program of its own, which imports `changes`, and calls what `makers` made after that.
import importlib
import os

import changes  # noqa: F401
import makers

makers.make()
importlib.import_module(os.environ.get("SETTINGS", "nothing"))
makers.text("Text")
