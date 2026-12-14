# A program of its own: it imports a module by a name read from the environment, which may be
# any module of the project, so what the modules imported so far hold may have been changed;
# then it imports the models, which run here with the registry not known. Python runs
# `models.py` again in the next program, in that program's own process.
import importlib
import os

from registry import REGISTRY

importlib.import_module(os.environ.get("SETTINGS_MODULE", "settings_module"))
import models
import views

reveal_type(models.Article)  # expect: type[Article]
reveal_type(models.Article.size)  # expect: Literal[3]
