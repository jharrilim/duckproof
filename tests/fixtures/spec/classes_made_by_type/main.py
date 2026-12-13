# Classes made by `type(name, bases, namespace)`, as the builtin `type` and the reference's
# class creation (3.3.3.3-3.3.3.6) define it: the class is made as a class statement makes
# one, by the most derived metaclass of its bases, whose `__new__` runs with the namespace;
# the namespace's keys become the class's attributes. The bases are not changed by it: only
# code that runs (the metaclass, `__init_subclass__`, `__set_name__`) could change them. A key
# whose value is not known gives the class an attribute under a name not known.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os

import models
from models import Base, Plain

key = "field_" + str(os.environ.get("CLASS_KEY", "x"))

# --- A key not known: the class has a name not known; its bases are as they were.
Sub = type("Sub", (Base,), {key: 1, "__module__": __name__})
reveal_type(Base.kind)  # expect: Literal["base"]
reveal_type(Base.helper())  # expect: Literal[1]
reveal_type(Sub.made_by)  # expect: Literal["Meta"]
reveal_type(Sub.kind)  # expect: Literal["base"]
reveal_type(getattr(Sub, key))  # expect: Literal[1]

Loose = type("Loose", (Plain,), {key: 2})
reveal_type(Plain.kind)  # expect: Literal["plain"]
reveal_type(Loose.kind)  # expect: Literal["plain"]

# --- Every key known: the class has what the namespace holds, made by the metaclass.
Known = type("Known", (Base,), {"other": 2})
reveal_type(Known.made_by)  # expect: Literal["Meta"]
reveal_type(Known.other)  # expect: Literal[2]
reveal_type(Known.kind)  # expect: Literal["base"]
reveal_type(type(Known) is models.Meta)  # expect: Literal[True]

# --- The base read from a module, as `models.Model` is.
Through = type("Through", (models.Base,), {key: 3, "__module__": __name__})
reveal_type(models.Base.kind)  # expect: Literal["base"]
reveal_type(Through.made_by)  # expect: Literal["Meta"]
reveal_type(issubclass(Through, Base))  # expect: Literal[True]

# --- A namespace holding functions, one closing over a class, as django's
# `subclass_exception` makes a model's `DoesNotExist`: the class holds them, and `type` hands
# them to nothing. The class closed over is as it was, and so are its methods.


class Owner(object):
    kind = "owner"
    seen = 0

    def note(self):
        Owner.seen += 1
        return "noted"


def exception_for(name, parents, attached_to):
    def __reduce__(self):
        return (getattr, (attached_to, name))

    def describe(self):
        return "made for " + name

    def count(self):
        Owner.seen += 1
        return Owner.seen

    namespace = {
        "__module__": __name__,
        "__reduce__": __reduce__,
        "describe": describe,
        "count": count,
        "owner_class": attached_to,
    }
    return type(name, parents, namespace)


DoesNotExist = exception_for("DoesNotExist", (Plain,), Owner)
reveal_type(DoesNotExist.kind)  # expect: Literal["plain"]
reveal_type(DoesNotExist().describe())  # expect: Literal["made for DoesNotExist"]
reveal_type(DoesNotExist.__reduce__(DoesNotExist())[1][0] is Owner)  # expect: Literal[True]
reveal_type(Owner.kind)  # expect: Literal["owner"]
reveal_type(Owner.seen)  # expect: Literal[0]
reveal_type(hasattr(Owner(), "note"))  # expect: Literal[True]
reveal_type(DoesNotExist.owner_class.kind)  # expect: Literal["owner"]
reveal_type(DoesNotExist().count())  # expect: Literal[1]
reveal_type(Owner.seen)  # expect: Literal[1]

# The same at module level, with no function around the call, and objects in the namespace:
# an object of a class of the project's, and a list. `type` calls nothing on them, and the
# class holds the same objects.


class Tally(object):
    total = 0

    def add_one(self):
        Tally.total += 1
        return Tally.total


tally = Tally()
names = ["first"]
Counter = type("Counter", (Plain,), {"tally": tally, "names": names})
reveal_type(Tally.total)  # expect: Literal[0]
reveal_type(Counter.tally is tally)  # expect: Literal[True]
reveal_type(Counter.names[0])  # expect: Literal["first"]
reveal_type(Counter.tally.add_one())  # expect: Literal[1]
reveal_type(Tally.total)  # expect: Literal[1]
