# A program of its own (9.1): it renames a function, hands a method that writes its class, and
# a class, to code not followed, gives a class an attribute under a name not known, and calls
# closures that change what they close over.
import functools
import json
import os
import pickle

import registry
import wrapper  # noqa: F401

functools.wraps(len)(registry.greet)
json.dumps({}, default=registry.Sized().grow)
setattr(registry.Named, os.environ.get("NAME", "label"), 1)
pickle.dumps(registry.Pickled)
registry.bump()
registry.add()
