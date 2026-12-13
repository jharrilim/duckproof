# A script of its own, which nothing imports: a program of its own (9.1). What it does to the
# registry, at its top level and in its `__main__` block, happens in its own program only.
import os
from importlib import import_module

import archive  # noqa: F401
import bundle  # noqa: F401
import hooks  # noqa: F401
import loaders  # noqa: F401
import receivers  # noqa: F401
import tasks  # noqa: F401
import themes  # noqa: F401
from registry import Defaults, registry

registry.ready = True
registry.settings = "admin"
Defaults.mode = "admin"


def configure():
    registry.names.append("admin")
    import_module(os.environ.get("SETTINGS_MODULE", "settings"))


if __name__ == "__main__":
    configure()
