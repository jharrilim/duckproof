# Handed to `atexit`, `toggle` may run at any time from now: what it reaches may change. It
# reaches `registry.settings`, not this module's `settings`, which keeps what it holds.
import atexit

import registry
from registry import toggle


class Box(object):
    def __init__(self):
        self.value = 1


settings = Box()
atexit.register(toggle)
reveal_type(settings.value)
reveal_type(registry.settings["debug"])
