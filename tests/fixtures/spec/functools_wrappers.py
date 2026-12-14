# Wrappers of a function from `functools`, as the Python Library Reference defines them:
# `lru_cache` and `cache` keep the function and call it only when the wrapper is called, a
# repeated call with equal arguments answered from the cache; `cached_property` calls its
# function on the first read through an object and keeps the value in the object's
# `__dict__`; `partial` calls its function with the arguments it was given first. A
# descriptor of the standard library, read through an object, gives what its `__get__` gives
# (language reference 3.3.2.3).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import functools

registry = {"ready": False}
calls = []


# --- Decorating keeps the function; nothing runs until the wrapper is called.
@functools.lru_cache()
def ready(name):
    calls.append(name)
    return registry["ready"]


reveal_type(registry["ready"])  # expect: Literal[False]
reveal_type(calls)  # expect: list[Never]
reveal_type(ready("a"))  # expect: Literal[False]
registry["ready"] = True
reveal_type(ready("b"))  # expect: Literal[True]


# --- Without parentheses, and `cache`.
@functools.lru_cache
def shout(name):
    return name.upper()


@functools.cache
def size(name):
    return len(name)


reveal_type(shout("x"))  # expect: Literal["X"]
reveal_type(size("abc"))  # expect: Literal[3]
reveal_type(shout.__wrapped__("y"))  # expect: Literal["Y"]
shout.cache_clear()


# --- `cached_property`: the function, called with the object on the first read, its value
# kept in the object's `__dict__`; through the class, the descriptor itself.
class Thing(object):
    def __init__(self):
        self.reads = 0

    @functools.cached_property
    def value(self):
        self.reads = self.reads + 1
        return 42


thing = Thing()
reveal_type(thing.value)  # expect: Literal[42]
reveal_type(thing.value)  # expect: Literal[42]
reveal_type(thing.reads)  # expect: Literal[1]
reveal_type(thing.__dict__["value"])  # expect: Literal[42]
reveal_type(type(Thing.__dict__["value"]).__name__)  # expect: Literal["cached_property"]


# --- `partial`: the function, called with what it was given first, then what it is given.
def join(a, b, sep="-"):
    return a + sep + b


first = functools.partial(join, "a")
reveal_type(first("b"))  # expect: Literal["a-b"]
dotted = functools.partial(join, sep=".")
reveal_type(dotted("a", "b"))  # expect: Literal["a.b"]
reveal_type(dotted("a", "b", sep="+"))  # expect: Literal["a+b"]
reveal_type(first.func is join)  # expect: Literal[True]
both = functools.partial(join, "a", "b")
reveal_type(both())  # expect: Literal["a-b"]
reveal_type(both(sep="/"))  # expect: Literal["a/b"]
reveal_type(both.args)  # expect: tuple[Literal["a"], Literal["b"]]
reveal_type(callable(both))  # expect: Literal[True]
# A partial of a partial: the arguments of the inner one come first.
then = functools.partial(functools.partial(join, sep=":"), "x")
reveal_type(then("y"))  # expect: Literal["x:y"]


# Keywords handed on with `**`, as django's `lazy_related_operation` does: kept, and given when
# what it made is called, after the models it is given by position.
class Field:
    def __init__(self):
        self.model = None


def resolve_related(model, related, field):
    field.model = related
    return model


def lazy_operation(function, *models, **kwargs):
    return function(*models)


def lazy_related(function, model, related, **kwargs):
    return lazy_operation(functools.partial(function, **kwargs), model, related)


field = Field()
reveal_type(lazy_related(resolve_related, "Article", "Reporter", field=field))  # expect: Literal["Article"]
reveal_type(field.model)  # expect: Literal["Reporter"]


# --- As django's template loader does: a cached function over a module's registry, decorated
# when the module is imported; the registry is as it was.
class Apps(object):
    def __init__(self):
        self.app_configs = {}
        self.ready = False


apps = Apps()


@functools.lru_cache()
def template_dirs(dirname):
    return [config for config in apps.app_configs]


reveal_type(apps.ready)  # expect: Literal[False]
reveal_type(template_dirs("templates"))  # expect: list[Never]


# --- The decorator `lru_cache(maxsize)` makes, held first and applied later.
memo = functools.lru_cache(maxsize=32)


def double(n):
    return n * 2


double = memo(double)
reveal_type(double(4))  # expect: Literal[8]


# --- As django imports it: from `functools` where it is there, else a fallback of its own (on
# Python 2). Either way, decorating runs nothing.
try:
    from functools import lru_cache
except ImportError:

    def lru_cache(maxsize=100):
        def decorating(function):
            return function

        return decorating


@lru_cache()
def first_ready():
    return apps.ready


reveal_type(apps.ready)  # expect: Literal[False]
reveal_type(first_ready())  # expect: Literal[False]


# --- A call with arguments equal to an earlier one's is answered from the cache.
reveal_type(ready("a"))  # expect: Literal[False]


# --- `update_wrapper(wrapper, wrapped)`: `wrapper`, given `wrapped`'s name; nothing is called.
def wrapped_ready():
    return apps.ready


def wrapper_ready():
    return wrapped_ready()


updated = functools.update_wrapper(wrapper_ready, wrapped_ready)
reveal_type(updated is wrapper_ready)  # expect: Literal[True]
reveal_type(updated.__name__)  # expect: Literal["wrapped_ready"]
reveal_type(apps.ready)  # expect: Literal[False]

# --- `update_wrapper` with a class as `wrapped`, and the names it assigns and updates given by
# keyword, as django's `View.as_view` calls it: nothing of the class is called or changed.


class BaseView(object):
    template = "base"

    def dispatch(self):
        return "dispatched"


def make_view():
    def view():
        return BaseView().dispatch()

    functools.update_wrapper(view, BaseView, updated=())
    functools.update_wrapper(view, BaseView.dispatch, assigned=())
    return view


made_view = make_view()
reveal_type(made_view.__wrapped__ is BaseView.dispatch)  # expect: Literal[True]
reveal_type(made_view.__name__)  # expect: Literal["BaseView"]
reveal_type(BaseView.template)  # expect: Literal["base"]
reveal_type(made_view())  # expect: Literal["dispatched"]


def view_with_dict():
    return None


functools.update_wrapper(view_with_dict, BaseView)
reveal_type(view_with_dict.template)  # expect: Literal["base"]

# --- What the cache of an `lru_cache` function has (Library Reference, `functools.lru_cache`):
# `cache_clear()` empties it and `cache_info()` tells how it was used, calling nothing and
# changing nothing else, as django's app registry clears `get_models`.


class AppRegistry(object):
    def __init__(self):
        self.ready = False
        self.models = ["Article"]

    @functools.lru_cache(maxsize=None)
    def get_models(self):
        return list(self.models)

    def clear_cache(self):
        self.get_models.cache_clear()


registry_apps = AppRegistry()
registry_apps.clear_cache()
reveal_type(registry_apps.ready)  # expect: Literal[False]
reveal_type(registry_apps.get_models.cache_clear())  # expect: None
reveal_type(len(registry_apps.models))  # expect: Literal[1]

counted_calls = []


@functools.lru_cache(maxsize=None)
def counted():
    counted_calls.append(1)
    return len(counted_calls)


counted()
counted.cache_clear()
counted()
reveal_type(len(counted_calls))  # expect: Literal[2]
reveal_type(counted.cache_info().misses)  # expect: Literal[1]
