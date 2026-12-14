# A program where the registry is not known either when the models run: what they do to it is
# not known here, as in `first.py`.
import importlib
import os

from registry import REGISTRY

importlib.import_module(os.environ.get("SETTINGS_MODULE", "settings_module"))
import models

reveal_type(models.Article.size)  # expect: Literal[3]
