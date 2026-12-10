# What a metaclass's methods do for the classes it makes, as the data model defines it (3.3):
# the special methods an operation on a class runs are its metaclass's, `isinstance(obj, C)`
# calling `type(C).__instancecheck__(C, obj)` and `issubclass(D, C)` calling
# `type(C).__subclasscheck__(C, D)` (3.3.4); the other methods of a metaclass are attributes of
# its classes, which run only when read or called through them. Making the class runs none of
# them.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
registry = {"ready": False}
log = []


class Query(object):
    def __init__(self):
        self.empty = True

    def is_empty(self):
        registry["ready"] = True
        return self.empty


class QuerySet(object):
    def __init__(self):
        self.query = Query()


class InstanceCheckMeta(type):
    def __instancecheck__(cls, instance):
        log.append("instance")
        return isinstance(instance, QuerySet) and instance.query.is_empty()

    def __subclasscheck__(cls, subclass):
        log.append("subclass")
        return subclass is QuerySet

    def describe(cls):
        return "made by InstanceCheckMeta"

    @property
    def kind(cls):
        return "empty"


# --- Making the class runs none of the metaclass's methods.
class EmptyQuerySet(metaclass=InstanceCheckMeta):
    pass


reveal_type(registry["ready"])  # expect: Literal[False]
reveal_type(len(log))  # expect: Literal[0]


# --- `isinstance` calls `__instancecheck__`, and gives what it returns as a bool.
reveal_type(isinstance(3, EmptyQuerySet))  # expect: Literal[False]
reveal_type(registry["ready"])  # expect: Literal[False]
reveal_type(isinstance(QuerySet(), EmptyQuerySet))  # expect: Literal[True]
reveal_type(registry["ready"])  # expect: Literal[True]
reveal_type(len(log))  # expect: Literal[2]

# Not for an object whose type is the class itself: that is an instance without asking.
reveal_type(isinstance(EmptyQuerySet(), EmptyQuerySet))  # expect: Literal[True]
reveal_type(len(log))  # expect: Literal[2]

# Against a tuple, the classes are tried in order until one matches.
reveal_type(isinstance(3, (int, EmptyQuerySet)))  # expect: Literal[True]
reveal_type(len(log))  # expect: Literal[2]
reveal_type(isinstance(3, (EmptyQuerySet, int)))  # expect: Literal[True]
reveal_type(len(log))  # expect: Literal[3]


# --- `issubclass` calls `__subclasscheck__`, even of the class itself.
reveal_type(issubclass(QuerySet, EmptyQuerySet))  # expect: Literal[True]
reveal_type(issubclass(EmptyQuerySet, EmptyQuerySet))  # expect: Literal[False]
reveal_type(len(log))  # expect: Literal[5]


# --- What the hook returns is taken as a bool.
class OneMeta(type):
    def __instancecheck__(cls, instance):
        return 1


class One(metaclass=OneMeta):
    pass


reveal_type(isinstance("x", One))  # expect: Literal[True]


# --- The other methods of a metaclass, read through the class.
reveal_type(EmptyQuerySet.describe())  # expect: Literal["made by InstanceCheckMeta"]
reveal_type(EmptyQuerySet.kind)  # expect: Literal["empty"]


# --- `except` catches by what the class inherits, whatever `__subclasscheck__` says.
class ErrorMeta(type):
    def __subclasscheck__(cls, subclass):
        log.append("except")
        return False


class Failure(Exception, metaclass=ErrorMeta):
    pass


class Particular(Failure):
    pass


try:
    raise Particular()
except Failure:
    caught = "yes"
reveal_type(caught)  # expect: Literal["yes"]


# --- As django makes such a class, through `six.with_metaclass`: a temporary class whose
# metaclass makes the real one.
def with_metaclass(meta, *bases):
    class metaclass(meta):
        def __new__(cls, name, this_bases, d):
            return meta(name, bases, d)

    return type.__new__(metaclass, "temporary_class", (), {})


settings = {"configured": True}


class SettingsCheck(type):
    def __instancecheck__(cls, instance):
        settings["configured"] = False
        return False


class Lazy(with_metaclass(SettingsCheck)):
    pass


reveal_type(settings["configured"])  # expect: Literal[True]
reveal_type(isinstance(1, Lazy))  # expect: Literal[False]
reveal_type(settings["configured"])  # expect: Literal[False]
