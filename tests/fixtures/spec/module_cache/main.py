# The module cache, as the language reference defines it (5.3.1): `sys.modules` maps the names of
# the modules loaded so far to the module objects. An entry read from it is the module object
# itself: what is set on it is set on the module. A module's attributes change only where code
# that has the module object sets them, so code that reaches `sys.modules` changes nothing until
# it runs.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os
import sys
import threading
from importlib import import_module

import app
import given
import helpers
import written

# `helpers` reaches `sys.modules`, in functions not yet called: nothing has been set on `app`.
reveal_type(hasattr(app, "default_app_config"))  # expect: Literal[False]


# --- An entry read by its name is the module; what is set on it is set on the module.
entry = sys.modules["app"]
reveal_type(entry is app)  # expect: Literal[True]
entry.flag = "set"
reveal_type(app.flag)  # expect: Literal["set"]


# --- As django makes an app's configuration: the module imported by its name, then asked
# for `default_app_config`, which an app module that does not define it does not have.
def create(name):
    try:
        module = import_module(name)
    except ImportError:
        module = None
        mod_path, _, cls_name = name.rpartition(".")
        if not mod_path:
            raise
    else:
        try:
            name = module.default_app_config
        except AttributeError:
            return ("plain", module)
        else:
            mod_path, _, cls_name = name.rpartition(".")
    return ("configured", import_module(mod_path))


reveal_type(create("app"))  # expect: tuple[Literal["plain"], module[app]]


# --- Code that only reads a module out of `sys.modules` and hands it on gives it no names,
# whether or not it is followed; nor does `setattr` on an object that is not a module.
reveal_type(helpers.lookup(os.environ.get("MODULE_CACHE_NAME", "app")) is not None)  # expect: Literal[True]
threading.Thread(target=helpers.lookup)
helpers.Settings(debug=True)
reveal_type(hasattr(app, "default_app_config"))  # expect: Literal[False]


# --- `setattr` on a module, under a name the program computes, binds that name in it (3.3.2.1).
setattr(given, "named", 1)
reveal_type(given.named)  # expect: Literal[1]
setattr(given, os.environ.get("MODULE_CACHE_ATTR", "computed"), 2)
reveal_type(hasattr(given, "computed"))  # expect: Literal[True]


# --- A module's `__dict__` is its namespace (5.4.4): what is written through it, it binds.
reveal_type(written.__dict__ is vars(written))  # expect: Literal[True]
written.__dict__["direct"] = 3
reveal_type(written.direct)  # expect: Literal[3]
written.__dict__.update({os.environ.get("MODULE_CACHE_KEY", "updated"): 4})
reveal_type(hasattr(written, "updated"))  # expect: Literal[True]


# --- Once code sets something on a module it reads out of `sys.modules` by a name not known,
# any module may have been given attributes there.
helpers.mark(os.environ.get("MODULE_CACHE_NAME", "app"))
reveal_type(app.marked)  # expect: Literal[True]
