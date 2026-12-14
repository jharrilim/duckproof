# The namespace a class statement makes (3.3.3.6): before the body runs, Python puts in it
# `__module__`, the `__name__` of the module whose code runs the statement, as that is then. A
# metaclass is handed it there, and `type` keeps it in the class's `__dict__`, where reading
# `__module__` on the class finds it. `type(name, bases, dict)` gives the class the `__name__`
# of the module that calls it, where the dict has none.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import models
import registry


class Here:
    pass


reveal_type(Here.__module__)  # expect: Literal["__main__"]
reveal_type(Here.__dict__["__module__"])  # expect: Literal["__main__"]
reveal_type(models.Plain.__module__)  # expect: Literal["models"]
reveal_type(models.Made.__module__)  # expect: Literal["models"]
reveal_type(models.Article.__module__)  # expect: Literal["models"]
reveal_type(registry.registered[("models", "Article")] is models.Article)  # expect: Literal[True]


class Seen(type):
    def __new__(mcs, name, bases, attrs):
        made = super().__new__(mcs, name, bases, attrs)
        made.given = attrs["__module__"]
        return made


class Watched(metaclass=Seen):
    pass


reveal_type(Watched.given)  # expect: Literal["__main__"]

# --- What `__name__` holds when the statement runs, bound again or not; or what the body sets.
__name__ = "renamed"


class Later:
    pass


class Own:
    __module__ = "elsewhere"


reveal_type(Later.__module__)  # expect: Literal["renamed"]
reveal_type(Own.__module__)  # expect: Literal["elsewhere"]
reveal_type(Here.__module__)  # expect: Literal["__main__"]
