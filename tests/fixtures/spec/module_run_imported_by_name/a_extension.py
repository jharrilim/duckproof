# A module some program may name in its settings: imported, it hands `contribute` to a class it
# gets from code that is not followed, which may be any class.
import fields
import os

target = __import__(os.environ.get("PLUGIN_TARGET", "cookie"))
fields.contribute(getattr(target, "CookieStorage", object), "plugin")
