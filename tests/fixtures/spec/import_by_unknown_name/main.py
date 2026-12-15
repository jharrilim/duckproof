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

# A module that may have been imported by the name not known, and was not, runs when it is
# imported by its name: what it makes then is new, and what the run that may have been did
# with what it made there (handed a function to code not followed) is not done to it.
settings_box.ready = True
import handlers  # noqa: E402

reveal_type(hasattr(handlers.describe, "cached"))  # expect: Literal[False]
reveal_type(handlers.describe(1))  # expect: Literal["1"]

# Here the name is `tool`: imported, a script runs as a module of its own, under its own name,
# so its `else` block runs and its `__main__` block does not.
from registry import flags  # noqa: E402

# Run where the first import by a name not known may have imported it, `tool.py` may write
# `registry.mode` again here, over what this program wrote.
registry.mode = "main"
import_module("to" + os.environ.get("TOOL_SUFFIX", "ol"))
reveal_type(flags.ready)  # expect: Literal[True]
reveal_type(registry.mode)  # expect: Literal["tool"]

# Here the name is `decorate`, which another program imported: what it does to functions and
# classes as it runs, it does here.
from registry import Sized, greet  # noqa: E402

import_module("deco" + os.environ.get("DECORATE_SUFFIX", "rate"))
reveal_type(greet.__name__)  # expect: Literal["len"]
reveal_type(Sized.size)  # expect: Literal[5]

# A name partly known (5.3, `importlib.import_module`): only a module whose name starts and
# ends as it does may be imported, and the packages above it. `tool.py`, which would write
# `registry.mode` again, is neither of these.
registry.mode = "known"
import_module(f"{os.environ.get('EXTRA_PREFIX', 'plugin')}_extra")
reveal_type(registry.mode)  # expect: Literal["known"]
import_module(f".l{os.environ.get('EXTRAS_NAME', 'oud')}", "extras")
reveal_type(registry.mode)  # expect: Literal["known"]
