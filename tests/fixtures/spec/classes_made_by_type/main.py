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

# --- Made in a function from what it is given, as django's `BaseManager.from_queryset`: each
# call makes a class of its own, named and holding what that call gave it. The function's
# definition, checked on its own where none of that is known, makes nothing of it.


class Manager(object):
    def counter(self):
        return 7

    @classmethod
    def from_queryset(cls, queryset_class, class_name=None):
        if class_name is None:
            class_name = "%sFrom%s" % (cls.__name__, queryset_class.__name__)
        class_dict = {"_queryset_class": queryset_class}
        class_dict.update({"label": class_name})
        return type(class_name, (cls,), class_dict)


class QuerySet(object):
    pass


Made = Manager.from_queryset(QuerySet)
reveal_type(Made.__name__)  # expect: Literal["ManagerFromQuerySet"]
reveal_type(Made.label)  # expect: Literal["ManagerFromQuerySet"]
reveal_type(Made._queryset_class is QuerySet)  # expect: Literal[True]
reveal_type(Made().counter())  # expect: Literal[7]


def kind_of(name):
    return type(name, (Plain,), {"kind_name": name})


First = kind_of("First")
reveal_type(First.kind_name)  # expect: Literal["First"]
Second = kind_of("Second")
reveal_type(Second.kind_name)  # expect: Literal["Second"]
reveal_type(First is Second)  # expect: Literal[False]


# --- A namespace too large to be followed key by key, whose keys are each one of a few names:
# the class has each, and no name besides; what its bases have is found as before.
class Holder(object):
    def kept(self):
        return "kept"


column_names = ("alpha", "beta", "gamma")
columns = {}
for number in range(70):
    columns[column_names[number % 3]] = number
Columns = type("Columns", (Holder,), columns)
reveal_type(Columns.alpha)  # expect: int
reveal_type(Columns().kept())  # expect: Literal["kept"]
reveal_type(hasattr(Columns, "delta"))  # expect: Literal[False]


# --- One call of `type`, made with different bases or names: each call makes a class of its
# own, with its own bases, as django's `from_queryset` does for `Manager` and `GeoManager`.
class FirstBase(object):
    def where(self):
        return "first"


class SecondBase(object):
    def where(self):
        return "second"


def made_from(base, label):
    return type(label, (base,), {"label": label})


FromFirst = made_from(FirstBase, "FromFirst")
FromSecond = made_from(SecondBase, "FromSecond")
reveal_type(FromFirst().where())  # expect: Literal["first"]
reveal_type(FromSecond().where())  # expect: Literal["second"]
reveal_type(FromSecond.label)  # expect: Literal["FromSecond"]
reveal_type(FromFirst is FromSecond)  # expect: Literal[False]


class Counted(object):
    def __init__(self):
        super(Counted, self).__init__()
        self.count = 1


def counted_from(base, extra):
    return type("Made", (base,), extra)


CountedA = counted_from(Counted, {"first": 1})


class CountedSub(CountedA):
    pass


CountedB = counted_from(CountedSub, {"second": 2})
reveal_type(CountedA().count)  # expect: Literal[1]
reveal_type(CountedB().count)  # expect: Literal[1]
reveal_type(CountedB.first)  # expect: Literal[1]
reveal_type(CountedB.second)  # expect: Literal[2]
