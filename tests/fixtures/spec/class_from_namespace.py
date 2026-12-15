# `type(name, bases, namespace)` (Library Reference, `type`; 3.3.3): makes a class inheriting
# from `bases`, each key of the namespace one of its attributes. Which values the namespace holds
# has no say in there being a class, or in what it inherits: only in what its attributes are.
# The namespace may hold names that are not known: those it is known to hold are there still.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os


class Query(object):
    kind = "query"


class Base(object):
    def contribute(self, name):
        return name


def method(self):
    return 1


# Every name known.
Plain = type("Plain", (Base,), {"query": Query, "method": method})
reveal_type(Plain.__name__)  # expect: Literal["Plain"]
reveal_type(Plain().contribute("x"))  # expect: Literal["x"]
reveal_type(Plain.query.kind)  # expect: Literal["query"]
reveal_type(Plain().method())  # expect: Literal[1]

# One name not known, its value of another kind than the one held before it.
namespace = {"query": Query}
namespace["from_" + str(os.getpid())] = method
Partly = type("Partly", (Base,), namespace)


class Child(Partly):
    pass


reveal_type(Partly.__name__)  # expect: Literal["Partly"]
reveal_type(Child.__bases__ == (Partly,))  # expect: Literal[True]
reveal_type(issubclass(Child, Base))  # expect: Literal[True]
reveal_type(Child().contribute("x"))  # expect: Literal["x"]
reveal_type(Child.query.kind)  # expect: Literal["query"]
reveal_type(hasattr(Child, "query"))  # expect: Literal[True]

# A name put in after one that is not known.
later = {}
later["from_" + str(os.getpid())] = method
later["query"] = Query
Later = type("Later", (Base,), later)
reveal_type(Later.query.kind)  # expect: Literal["query"]
reveal_type(Later().contribute("x"))  # expect: Literal["x"]


# As django makes a manager's class: one name written out, then those of another dict, some of
# which are left out on a condition.
class Manager(object):
    def contribute(self, name):
        return name

    @classmethod
    def methods(cls):
        found = {}
        for name in ["first", "last", "contribute"]:
            if hasattr(cls, name):
                continue
            found[name] = method
        return found

    @classmethod
    def from_query(cls, query):
        held = {"query": query}
        held.update(cls.methods())
        return type("ManagerFrom" + query.__name__, (cls,), held)


class Objects(Manager.from_query(Query)):
    pass


reveal_type(Objects.query.kind)  # expect: Literal["query"]
reveal_type(Objects().contribute("x"))  # expect: Literal["x"]
reveal_type(Objects().first())  # expect: Literal[1]
