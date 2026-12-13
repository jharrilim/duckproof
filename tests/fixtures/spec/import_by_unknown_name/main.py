# An import by a name that is not known (5.3, `importlib.import_module`), here taken from the
# environment as Django takes its settings module: it imports one module, running its body if
# this program has not imported it yet, or none of the project's. Which one is not known, so
# what any of them would change is not known after it; what none of them changes is as it was.
# A script among them, imported, runs as an import: its `if __name__ == "__main__":` block
# does not run.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
from importlib import import_module

import registry
from registry import catalog, counter, settings_box

reveal_type(settings_box.ready)  # expect: Literal[False]
reveal_type(counter.value)  # expect: Literal[0]
reveal_type(len(catalog.names))  # expect: Literal[0]
reveal_type(registry.mode)  # expect: Literal["base"]

settings = import_module(os.environ.get("APP_SETTINGS", "app_settings"))

# None of the modules that may have been imported changes this one: `tool.py` changes it only
# in its `__main__` block.
reveal_type(settings_box.ready)  # expect: Literal[False]
# Others may have: `tool.py` imported changes `counter`, and `plugins.py` registers itself.
reveal_type(counter.value)  # expect: Literal[0]
reveal_type(len(catalog.names))  # expect: Literal[0]
# A name one binds in a module that had run.
reveal_type(registry.mode)  # expect: Literal["base"]

# Imported here by its name, `plugins.py` runs if it has not.
import plugins  # noqa: E402,F401

reveal_type(len(catalog.names))  # expect: Literal[1]
