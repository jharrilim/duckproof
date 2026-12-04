# A dict whose keys are all strings written out is followed key by key: what each holds, and
# whether it is certainly there. Something put in under a key that is not known gives that up.
import copy

from unseen import unknown_flag

ages = {"ann": 30, "bob": 41}
reveal_type(ages["ann"])
reveal_type(ages.get("cat"))
reveal_type(ages.get("cat", 0))
reveal_type("ann" in ages)
reveal_type("cat" not in ages)

# Put in on one path only: it may be there.
if unknown_flag:
    ages["cat"] = "nine"
reveal_type(ages.get("cat"))
reveal_type(ages.pop("bob"))
reveal_type(ages.get("bob", None))
reveal_type(ages.setdefault("dan", 7))


# `**options`, with keys that are certainly there: each is passed.
def connect(host, port=0):
    return port


options = {"host": "h", "port": 5}
reveal_type(connect(**options))
connect(**{"port": 5})  # error: `connect` is missing `host`


# Gone through key by key, in order: the body runs for each with the key it is.
totals = {}
for name in {"x": 1, "y": 2}:
    totals[name] = name
reveal_type(totals["x"])
reveal_type(totals["y"])

found = None
for key, value in {"_hidden": 0, "size": 3, "name": None}.items():
    if key.startswith("_"):
        continue
    if value is None:
        break
    found = key
reveal_type(found)


# `setattr` under a name a parameter is given: an attribute like any other.
class Box(object):
    def __init__(self, **values):
        self.size = 0
        for key, value in values.items():
            setattr(self, key, value)


reveal_type(Box(size=3).size)
reveal_type(Box(colour="red").colour)
Box(colour="red").weight  # error: `Box` has no attribute `weight`


# A copy of an object of the project's holds what the original does.
original = Box(size=2)
duplicate = copy.deepcopy(original)
reveal_type(duplicate.size)
duplicate.size = 5
reveal_type(original.size)


# A metaclass that takes a name out of the namespace: the class it makes does not have it.
class Base(type):
    def __new__(mcs, name, bases, namespace):
        namespace.pop("Meta", None)
        return super(Base, mcs).__new__(mcs, name, bases, namespace)


class Model(metaclass=Base):
    class Meta:
        table = "model"

    size = 1


reveal_type(Model.size)
reveal_type(hasattr(Model, "Meta"))
