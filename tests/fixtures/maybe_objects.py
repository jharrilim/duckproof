# A value that is an object on one path and something not known on another is still that
# object, or something else: what is done through it may be done to the object, and nothing
# else is forgotten about it.
import os

import missing_module


class Box(object):
    def __init__(self):
        self.value = 1


box = Box()
either = box if os.environ.get("EITHER") else missing_module.thing
reveal_type(box.value)
# Written through: it may be the box, which may hold either now.
either.value = 2
reveal_type(box.value)

kept = Box()
other = kept if os.environ.get("OTHER") else missing_module.thing
# Something else set on it leaves what the box holds alone.
other.label = "x"
reveal_type(kept.value)
# Nothing is said of it that rests on what the box is: it may be anything.
other.missing_attr
reveal_type(kept.value)
# Handed to code that is not followed, the box goes with it.
missing_module.use(other)
reveal_type(kept.value)


# A function handed to code that is not followed may run at any time: what it writes on the
# objects it reaches may be there.
class Settings(object):
    def __init__(self):
        self.debug = False


def configure(flag):
    picked.debug = flag


picked = Settings() if os.environ.get("A") else Settings()
reveal_type(picked.debug)
missing_module.register(configure)
reveal_type(picked.debug)
