# Each program runs a module's body the first time it imports it, in its own state (5.3.1,
# 9.1). Here the settings name `cookie`, so `loader.py` imports that module and no other:
# `a_extension.py` does not run, and no class but those it would have reached gets an `_meta`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
from importlib import import_module

from config import settings

settings.configure(storage="cookie")
import user


class Plain(object):
    pass


# A `def` does not run its body (8.7): the import it makes by a name not known is made where it
# is called, and it is not.
def load_named():
    return import_module(os.environ.get("MESSAGE_STORAGE", "cookie"))


reveal_type(user.uses.CookieStorage.kept)  # expect: Literal["cookie"]
reveal_type(hasattr(Plain, "_meta"))  # expect: Literal[False]
