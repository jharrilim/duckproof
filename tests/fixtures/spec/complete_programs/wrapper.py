# Renames a function, calls a closure and gives a class an attribute under a name not known as
# it is imported, in whichever program imports it.
import functools
import os

import registry

functools.wraps(len)(registry.welcome)
registry.add_more()
setattr(registry.Tagged, os.environ.get("ATTRIBUTE", "kind"), "tagged")
