# A module imported by a name worked out as the program runs may be any module of the project
# that has not run yet: here `plugin`, which fills the registry. Before, the registry was taken
# to be the empty dict `registry` made, and reading what the plugin put in was said to fail.
import importlib
import sys

import registry


def load(name):
    importlib.import_module(name)
    return registry.REGISTRY["plugin"]


def load_builtin(name):
    __import__(name)
    return registry.REGISTRY["plugin"]


if len(sys.argv) > 1:
    load(sys.argv[1])
    load_builtin(sys.argv[1])
