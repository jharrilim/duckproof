# Attribute access, as the Python language reference defines it: "Customizing attribute
# access" (3.3.2) and its parts on module attributes (3.3.2.1), descriptors (3.3.2.2-3) and
# `__slots__` (3.3.2.4), with the builtins that go through it (`getattr`, `setattr`,
# `delattr`, `hasattr`, `vars`) and `obj.__dict__`.
#
# Each `# expect:` is what Python determines at that point, written as the checker writes
# types: the conformance test (tests/spec.rs) compares the checker's answer with it, and has
# Python confirm it.
import types

from unseen import unknown_flag


# --- Default lookup: the object's own `__dict__`, then its class and the classes it inherits
# from, in method resolution order.


class Base(object):
    shared = "base"
    overridden = "base"


class Derived(Base):
    overridden = "derived"


class Left(Base):
    side = "left"


class Right(Base):
    side = "right"
    overridden = "right"


class Diamond(Left, Right):
    pass


d = Derived()
reveal_type(d.shared)  # expect: Literal["base"]
reveal_type(d.overridden)  # expect: Literal["derived"]
d.shared = "own"
reveal_type(d.shared)  # expect: Literal["own"]
reveal_type(Derived.shared)  # expect: Literal["base"]
reveal_type(Diamond().side)  # expect: Literal["left"]
reveal_type(Diamond().overridden)  # expect: Literal["right"]


# --- `__getattr__` runs only when the default lookup fails, an `AttributeError` from a
# property's getter included.


class Fallback(object):
    present = 1

    def __getattr__(self, name):
        return "fallback " + name

    @property
    def broken(self):
        raise AttributeError("broken")


fb = Fallback()
reveal_type(fb.present)  # expect: Literal[1]
reveal_type(fb.missing)  # expect: Literal["fallback missing"]
reveal_type(fb.broken)  # expect: Literal["fallback broken"]
fb.present = 2
reveal_type(fb.present)  # expect: Literal[2]


# --- `__getattribute__` runs for every read; `__getattr__` only if it raises
# `AttributeError`.


class Everything(object):
    present = 1

    def __getattribute__(self, name):
        if name == "secret":
            raise AttributeError(name)
        return "every " + name

    def __getattr__(self, name):
        return "after " + name


ev = Everything()
reveal_type(ev.present)  # expect: Literal["every present"]
reveal_type(ev.secret)  # expect: Literal["after secret"]


# --- `__setattr__` and `__delattr__` take every assignment and deletion;
# `object.__setattr__` stores as the default would.


class Recorder(object):
    def __init__(self):
        object.__setattr__(self, "log", [])

    def __setattr__(self, name, value):
        self.log.append(name)
        object.__setattr__(self, name, value * 2)

    def __delattr__(self, name):
        self.log.append("del " + name)
        object.__delattr__(self, name)


rec = Recorder()
rec.size = 3
reveal_type(rec.size)  # expect: Literal[6]
reveal_type(rec.log)  # expect: list[Literal["size"]]
del rec.size
reveal_type(hasattr(rec, "size"))  # expect: Literal[False]
reveal_type(rec.log)  # expect: list[Literal["size"] | Literal["del size"]]


# --- Deleting an attribute takes it off the object: the class's shows through again.


class Plain(object):
    colour = "red"


p = Plain()
p.colour = "blue"
reveal_type(p.colour)  # expect: Literal["blue"]
del p.colour
reveal_type(p.colour)  # expect: Literal["red"]


# --- The builtins: `getattr`, `setattr`, `delattr`, `hasattr` go through the same lookup.


class Box(object):
    size = 1

    def __init__(self):
        self.label = "box"


box = Box()
name = "label"
reveal_type(getattr(box, "size"))  # expect: Literal[1]
reveal_type(getattr(box, name))  # expect: Literal["box"]
reveal_type(getattr(box, "missing", None))  # expect: None
reveal_type(getattr(box, name, None))  # expect: Literal["box"]
reveal_type(hasattr(box, "size"))  # expect: Literal[True]
reveal_type(hasattr(box, "missing"))  # expect: Literal[False]
# `hasattr` is `getattr` that does not raise `AttributeError` (Library Reference): the name is
# any string, held in a variable or given to a function as well as written out.
reveal_type(hasattr(box, name))  # expect: Literal[True]
absent = "missing"
reveal_type(hasattr(box, absent))  # expect: Literal[False]

# `getattr(obj, name)` is `obj.<name>` for whatever string `name` evaluates to (Library
# Reference): a name built from known strings, with an f-string, `+` or `%`, is read as the one
# written out is, and one the object lacks raises `AttributeError` as the read written out does.


class Handlers(object):
    def handle_start(self):
        return "started"

    def dispatch(self, kind):
        return getattr(self, "handle_" + kind)()


handlers = Handlers()
kind = "start"
reveal_type(getattr(handlers, f"handle_{kind}")())  # expect: Literal["started"]
reveal_type(getattr(handlers, "handle_%s" % kind)())  # expect: Literal["started"]
reveal_type(handlers.dispatch("start"))  # expect: Literal["started"]


def dispatch_or(kind):
    try:
        return handlers.dispatch(kind)
    except AttributeError:
        return "no handler"


reveal_type(dispatch_or("stop"))  # expect: Literal["no handler"]
reveal_type(dispatch_or("start"))  # expect: Literal["started"]


def has(obj, attr):
    return hasattr(obj, attr)


reveal_type(has(box, "size"))  # expect: Literal[True]
reveal_type(has(box, "missing"))  # expect: Literal[False]
setattr(box, "size", 5)
reveal_type(box.size)  # expect: Literal[5]
reveal_type(Box.size)  # expect: Literal[1]
setattr(box, name, "crate")
reveal_type(box.label)  # expect: Literal["crate"]
delattr(box, "size")
reveal_type(box.size)  # expect: Literal[1]


# --- An object's `__dict__` holds its own attributes; writing into it sets them, past
# `__setattr__`; `vars(obj)` is the same dict.


class Doubler(object):
    def __setattr__(self, name, value):
        object.__setattr__(self, name, value * 2)


db = Doubler()
db.__dict__["n"] = 4
reveal_type(db.n)  # expect: Literal[4]
db.n = 4
reveal_type(db.n)  # expect: Literal[8]
reveal_type(db.__dict__["n"])  # expect: Literal[8]
reveal_type(vars(db)["n"])  # expect: Literal[8]
reveal_type(vars(db) is db.__dict__)  # expect: Literal[True]


# --- Asked what its `__dict__` holds, an object is only read: `in` and `not in` (6.10.2),
# `len`, a truth test (`if`, `not`, `bool`) and `repr` call the dict's own methods, which
# keep nothing and hand the dict nowhere. The object keeps what it holds, and so do the
# objects it holds.


class Named(object):
    def __init__(self):
        self.name = "headline"


asked = Named()
reveal_type("name" in asked.__dict__)  # expect: Literal[True]
reveal_type("other" in asked.__dict__)  # expect: Literal[False]
reveal_type("other" not in asked.__dict__)  # expect: Literal[True]
reveal_type("name" in vars(asked))  # expect: Literal[True]
reveal_type(len(asked.__dict__))  # expect: Literal[1]
reveal_type(bool(asked.__dict__))  # expect: Literal[True]
reveal_type(not asked.__dict__)  # expect: Literal[False]
reveal_type("full" if asked.__dict__ else "empty")  # expect: Literal["full"]
reveal_type(repr(asked.__dict__))  # expect: str
if asked.__dict__:
    reveal_type(asked.name)  # expect: Literal["headline"]
while not asked.__dict__:
    break
reveal_type([key for key in ("name", "size") if key in asked.__dict__])  # expect: list[Literal["name"]]
reveal_type(asked.name)  # expect: Literal["headline"]


class Registry(object):
    CACHED = ("fields", "names")

    def __init__(self):
        self.held = []

    def add(self, item):
        self.held.append(item)
        self.expire()

    def expire(self):
        for key in self.CACHED:
            if key in self.__dict__:
                delattr(self, key)


held = Named()
registry = Registry()
registry.add(held)
reveal_type(held.name)  # expect: Literal["headline"]
reveal_type(registry.held[0].name)  # expect: Literal["headline"]


# --- 3.3.2.1: a module's `__getattr__` answers names the module does not have.

mod = types.ModuleType("mod")
mod.real = "real"
mod.__getattr__ = lambda name: "lazy " + name
reveal_type(mod.real)  # expect: Literal["real"]
reveal_type(mod.other)  # expect: Literal["lazy other"]


# --- 3.3.2.2-3: descriptors. A data descriptor (`__set__` or `__delete__`) on the class wins
# over the object's own `__dict__`; a non-data descriptor (only `__get__`) loses to it.
# Through the class, `__get__` is called with `None` for the instance.


class Data(object):
    def __get__(self, instance, owner):
        if instance is None:
            return "class " + owner.__name__
        return "data"

    def __set__(self, instance, value):
        instance.__dict__["stored"] = value


class NonData(object):
    def __get__(self, instance, owner):
        return "non-data"


class Described(object):
    data = Data()
    nondata = NonData()


ds = Described()
reveal_type(ds.data)  # expect: Literal["data"]
reveal_type(Described.data)  # expect: Literal["class Described"]
ds.__dict__["data"] = "own"
reveal_type(ds.data)  # expect: Literal["data"]
ds.data = "given"
reveal_type(ds.stored)  # expect: Literal["given"]
reveal_type(ds.nondata)  # expect: Literal["non-data"]
ds.nondata = "own"
reveal_type(ds.nondata)  # expect: Literal["own"]


# --- `__set_name__` is called with the owner class and the name, when the class is made.


class Named(object):
    def __set_name__(self, owner, name):
        self.name = name
        self.owner = owner

    def __get__(self, instance, owner):
        return self.name


class HasNamed(object):
    first = Named()


reveal_type(HasNamed().first)  # expect: Literal["first"]
reveal_type(HasNamed.__dict__["first"].owner)  # expect: type[HasNamed]


# --- Functions are non-data descriptors: read through an object they are bound to it;
# through the class they are plain functions. `staticmethod` and `classmethod` change that.
# A property is a data descriptor.


class Methods(object):
    def plain(self):
        return self

    @staticmethod
    def static():
        return "static"

    @classmethod
    def klass(cls):
        return cls

    @property
    def prop(self):
        return "prop"


m = Methods()
reveal_type(m.plain())  # expect: Methods
reveal_type(Methods.plain(m))  # expect: Methods
reveal_type(m.static())  # expect: Literal["static"]
reveal_type(Methods.static())  # expect: Literal["static"]
reveal_type(m.klass())  # expect: type[Methods]
reveal_type(Methods.klass())  # expect: type[Methods]
reveal_type(Methods.prop)  # expect: property
reveal_type(m.prop)  # expect: Literal["prop"]
m.__dict__["prop"] = "own"
reveal_type(m.prop)  # expect: Literal["prop"]
m.__dict__["plain"] = "own"
reveal_type(m.plain)  # expect: Literal["own"]


# --- `super()` finds what the next class in the method resolution order has, binding it to
# the object.


class Greeter(object):
    def greet(self):
        return "base"


class LoudGreeter(Greeter):
    def greet(self):
        return super().greet() + "!"


reveal_type(LoudGreeter().greet())  # expect: Literal["base!"]


# --- A class's attributes: data descriptors of its metaclass first, then what the class and
# its bases hold (their descriptors called with no instance), then the rest of the
# metaclass's.


class Meta(type):
    tag = "meta"
    both = "meta"

    @property
    def described(cls):
        return "meta property"


class WithMeta(metaclass=Meta):
    both = "class"
    described = "class"


reveal_type(WithMeta.tag)  # expect: Literal["meta"]
reveal_type(WithMeta.both)  # expect: Literal["class"]
reveal_type(WithMeta.described)  # expect: Literal["meta property"]
reveal_type(hasattr(WithMeta(), "tag"))  # expect: Literal[False]


# --- 3.3.2.4: `__slots__`. Objects of a class with slots (and no `__dict__` among them) have
# no `__dict__`; assigning a name not in the slots raises `AttributeError`. A subclass
# without `__slots__` has a `__dict__` again.


class Slotted(object):
    __slots__ = ("x",)

    def __init__(self):
        self.x = 1


class Unslotted(Slotted):
    pass


s = Slotted()
reveal_type(s.x)  # expect: Literal[1]
reveal_type(hasattr(s, "__dict__"))  # expect: Literal[False]
try:
    s.y = 2
    outcome = "set"
except AttributeError:
    outcome = "refused"
reveal_type(outcome)  # expect: Literal["refused"]
u = Unslotted()
u.y = 2
reveal_type(u.y)  # expect: Literal[2]
reveal_type(type(Slotted.__dict__["x"]).__name__)  # expect: Literal["member_descriptor"]


# --- `object.__setattr__` assigns as the default does: through a data descriptor on the
# class, or into the object's `__dict__`; `super().__setattr__` reaches it from a subclass's
# hook. Writing into `obj.__dict__` goes past both, in a method as anywhere.


class SetDescriptor(object):
    def __get__(self, instance, owner):
        if instance is None:
            return self
        return instance.__dict__.get("_stored", "unset")

    def __set__(self, instance, value):
        instance.__dict__["_stored"] = "set " + value


class Direct(object):
    value = SetDescriptor()

    def __init__(self):
        object.__setattr__(self, "a", 1)
        object.__setattr__(self, "value", "v")
        self.__dict__["b"] = 2


direct = Direct()
reveal_type(direct.a)  # expect: Literal[1]
reveal_type(direct.b)  # expect: Literal[2]
reveal_type(direct.value)  # expect: Literal["set v"]


class AddsOne(object):
    def __setattr__(self, name, value):
        object.__setattr__(self, name, value + 1)


class TimesTen(AddsOne):
    def __setattr__(self, name, value):
        super(TimesTen, self).__setattr__(name, value * 10)


tens = TimesTen()
tens.n = 2
reveal_type(tens.n)  # expect: Literal[21]


# --- A hook decides what an assignment or deletion does: it may drop the value, refuse some
# names, or keep what was to be deleted.


class Dropping(object):
    def __setattr__(self, name, value):
        pass


dropping = Dropping()
dropping.x = 1
reveal_type(hasattr(dropping, "x"))  # expect: Literal[False]


class Strict(object):
    def __setattr__(self, name, value):
        if name.startswith("_"):
            raise AttributeError(name)
        object.__setattr__(self, name, value)


strict = Strict()
try:
    strict._hidden = 1
    outcome = "set"
except AttributeError:
    outcome = "refused"
reveal_type(outcome)  # expect: Literal["refused"]
strict.shown = 1
reveal_type(strict.shown)  # expect: Literal[1]


class Keeping(object):
    def __init__(self):
        self.log = []
        self.kept = 1

    def __delattr__(self, name):
        self.log.append(name)


keeping = Keeping()
del keeping.kept
delattr(keeping, "kept")
reveal_type(keeping.kept)  # expect: Literal[1]
reveal_type(keeping.log)  # expect: list[Literal["kept"]]


# --- A lazy object, as django's settings are: it keeps what it wraps through its own
# `__dict__`, sets each option on a holder through the holder's hook, and answers reads it
# does not have from what it wraps.
empty = object()


class Defaults(object):
    DEBUG = False
    INSTALLED_APPS = []


class SettingsHolder(object):
    def __init__(self, defaults):
        self.__dict__["_deleted"] = set()
        self.defaults = defaults

    def __getattr__(self, name):
        if name in self._deleted:
            raise AttributeError(name)
        return getattr(self.defaults, name)

    def __setattr__(self, name, value):
        self._deleted.discard(name)
        object.__setattr__(self, name, value)


class Lazy(object):
    _wrapped = None

    def __init__(self):
        self._wrapped = empty

    def __getattr__(self, name):
        return getattr(self._wrapped, name)

    def __setattr__(self, name, value):
        if name == "_wrapped":
            self.__dict__["_wrapped"] = value
        else:
            setattr(self._wrapped, name, value)

    def configure(self, **options):
        holder = SettingsHolder(Defaults)
        for name, value in options.items():
            setattr(holder, name, value)
        self._wrapped = holder


settings = Lazy()
settings.configure(INSTALLED_APPS=["tests.basic"])
reveal_type(settings.INSTALLED_APPS)  # expect: list[Literal["tests.basic"]]
reveal_type(settings.DEBUG)  # expect: Literal[False]


# --- A property read through its class is the property object itself (3.3.2.3): its `fget`
# and `fset` are the functions, and run as called. A setter runs where a value is assigned, or
# where `fset` is called, not where it is defined.
charset = {"name": "utf-8", "set": False}


class HttpResponse(object):
    def __init__(self):
        self._content = ""

    @property
    def content(self):
        return self._content

    @content.setter
    def content(self, value):
        charset["set"] = True
        self._content = value + "-" + charset["name"]


reveal_type(charset["set"])  # expect: Literal[False]
reveal_type(isinstance(HttpResponse.content, property))  # expect: Literal[True]
reveal_type(HttpResponse.content.fdel)  # expect: None
response = HttpResponse()
reveal_type(HttpResponse.content.fget(response))  # expect: Literal[""]
HttpResponse.content.fset(response, "body")
reveal_type(response.content)  # expect: Literal["body-utf-8"]
reveal_type(charset["set"])  # expect: Literal[True]


# A subclass's setter calling its base's through the property, as django's template responses do.
class TemplateResponse(HttpResponse):
    @property
    def content(self):
        return super(TemplateResponse, self).content

    @content.setter
    def content(self, value):
        HttpResponse.content.fset(self, value)
        self._is_rendered = True


rendered = TemplateResponse()
rendered.content = "page"
reveal_type(rendered.content)  # expect: Literal["page-utf-8"]
reveal_type(rendered._is_rendered)  # expect: Literal[True]



# `property(fget, fset, fdel, doc)` called as a function makes the same descriptor, as bottle's
# responses make their `status`: assigning runs the setter, which sets what the getter reads.
class Response(object):
    def __init__(self, status=None):
        self.status = status or 200

    def _get_status(self):
        return self._status_line

    def _set_status(self, status):
        if not 100 <= status <= 999:
            raise ValueError("Status code out of range.")
        self._status_code = status
        self._status_line = "%d OK" % status

    status = property(_get_status, _set_status, None, "The status line.")


reveal_type(Response().status)  # expect: Literal["200 OK"]
reveal_type(Response(404)._status_code)  # expect: Literal[404]
reveal_type(Response.status.fdel)  # expect: None

# --- The function a `staticmethod` or `classmethod` holds, taken out of the class's `__dict__`.
class Made(object):
    @staticmethod
    def make():
        return "made"

    @classmethod
    def build(cls):
        return "built"


reveal_type(Made.__dict__["make"].__func__())  # expect: Literal["made"]
reveal_type(Made.__dict__["build"].__func__(Made))  # expect: Literal["built"]

# --- `hasattr` on the objects `property`, `staticmethod` and `classmethod` make (Library
# Reference, the builtins): a property has no `__dict__`, so it has what its type defines and
# nothing else; a static or class method has one (from Python 3.10), as a function has, so it
# also has what is set on it.


def plain_method(self):
    return 1


as_property = property(plain_method)
as_static = staticmethod(plain_method)
as_class = classmethod(plain_method)
reveal_type(hasattr(as_property, "contribute_to_class"))  # expect: Literal[False]
reveal_type(hasattr(as_static, "contribute_to_class"))  # expect: Literal[False]
reveal_type(hasattr(as_class, "contribute_to_class"))  # expect: Literal[False]
reveal_type(hasattr(as_property, "fget"))  # expect: Literal[True]
reveal_type(hasattr(as_property, "setter"))  # expect: Literal[True]

tagged = classmethod(plain_method)
tagged.marked_on_method = True
reveal_type(hasattr(tagged, "marked_on_method"))  # expect: Literal[True]
reveal_type(hasattr(as_static, "marked_on_method"))  # expect: Literal[False]

# --- `hasattr` on a builtin class (data model 3.2): a builtin type cannot be given attributes,
# so it has what it defines, what it inherits, and what `type` gives every class, and nothing
# else. `has_key` is a method of Python 2's `dict`, which this check keeps to.


class Rooted(object):
    pass


reveal_type(hasattr(int, "contribute_to_class"))  # expect: Literal[False]
reveal_type(hasattr(Rooted.__mro__[-1], "declared_fields"))  # expect: Literal[False]
reveal_type(hasattr(type(1), "declared_fields"))  # expect: Literal[False]
reveal_type(hasattr(int, "real"))  # expect: Literal[True]
reveal_type(hasattr(dict, "fromkeys"))  # expect: Literal[True]
reveal_type(hasattr(dict, "mro"))  # expect: Literal[True]
reveal_type(hasattr(dict, "has_key"))  # expect: Literal[False]

# A name no module binds is looked up in the builtins module (4.2.2): `object`, `Exception`
# and the other exceptions are the builtin classes there, as `int` is.
reveal_type(object is Rooted.__mro__[-1])  # expect: Literal[True]
reveal_type(hasattr(object, "contribute_to_class"))  # expect: Literal[False]
reveal_type(hasattr(Exception, "_meta"))  # expect: Literal[False]
reveal_type(hasattr(ValueError, "with_traceback"))  # expect: Literal[True]
reveal_type(issubclass(ValueError, Exception))  # expect: Literal[True]
reveal_type(issubclass(KeyError, LookupError))  # expect: Literal[True]
reveal_type(issubclass(Rooted, Exception))  # expect: Literal[False]
# As django picks the bases of a model's `DoesNotExist`: those of its parents that are models,
# else the default.
reveal_type(tuple(base for base in [object] if hasattr(base, "_meta")) or (LookupError,))  # expect: tuple[stub[builtins.LookupError]]


# --- As django's `Options` reads a model's `class Meta`: for each option name, the value
# `Meta` gives it, if `Meta` has the name, else the default. `Meta` has no `apps`: the
# default stays.
class Registry(object):
    pass


registry = Registry()
OPTION_NAMES = ("ordering", "apps", "app_label")


class Options(object):
    default_apps = registry

    def __init__(self, meta):
        self.meta = meta
        self.ordering = []
        self.app_label = None
        self.apps = self.default_apps

    def contribute_to_class(self):
        meta_attrs = self.meta.__dict__.copy()
        for attr in self.meta.__dict__:
            if attr.startswith("_"):
                del meta_attrs[attr]
        for attr_name in OPTION_NAMES:
            if attr_name in meta_attrs:
                setattr(self, attr_name, meta_attrs.pop(attr_name))
            elif hasattr(self.meta, attr_name):
                setattr(self, attr_name, getattr(self.meta, attr_name))
        del self.meta


class Meta:
    ordering = ("-pub_date",)


options = Options(Meta)
options.contribute_to_class()
reveal_type(options.apps)  # expect: Registry
reveal_type(options.ordering)  # expect: tuple[Literal["-pub_date"]]
reveal_type(options.app_label)  # expect: None


# --- `delattr(obj, name)` is `del obj.<name>` for whatever string `name` holds: under one of
# several names known, that one is deleted, and nothing else is touched.
class Cache(object):
    KEYS = {"fields", "names"}

    def __init__(self):
        self.fields = 1
        self.names = 2
        self.other = 3

    def expire(self):
        for key in self.KEYS:
            if key in self.__dict__:
                delattr(self, key)


cache = Cache()
cache.expire()
reveal_type(cache.other)  # expect: Literal[3]
reveal_type(hasattr(cache, "fields"))  # expect: Literal[False]
reveal_type(hasattr(cache, "names"))  # expect: Literal[False]

one = Cache()
key = "fields" if unknown_flag else "names"
delattr(one, key)
reveal_type(one.other)  # expect: Literal[3]
reveal_type(hasattr(one, "fields"))  # expect: bool
reveal_type(hasattr(one, "names"))  # expect: bool

each = Cache()
for name in ("fields", "names"):
    delattr(each, name)
reveal_type(hasattr(each, "fields"))  # expect: Literal[False]
reveal_type(each.other)  # expect: Literal[3]


# --- A name it does not have raises `AttributeError`.
missing = Cache()
try:
    delattr(missing, "absent" if unknown_flag else "nowhere")
except AttributeError:
    reveal_type("raised")  # expect: Literal["raised"]


# --- Deleting goes past a descriptor of the class with no `__set__` or `__delete__` (3.3.2.2):
# the object's own attribute goes, and the descriptor answers again.
class cached(object):
    def __init__(self, func):
        self.func = func

    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        value = instance.__dict__["total"] = self.func(instance)
        return value


class Lazy(object):
    def __init__(self):
        self.kept = "kept"

    @cached
    def total(self):
        return 6


lazy = Lazy()
reveal_type(lazy.total)  # expect: Literal[6]
reveal_type("total" in lazy.__dict__)  # expect: Literal[True]
del lazy.total
reveal_type("total" in lazy.__dict__)  # expect: Literal[False]
reveal_type(lazy.kept)  # expect: Literal["kept"]
reveal_type(lazy.total)  # expect: Literal[6]
fresh = Lazy()
delattr(fresh, "kept")
reveal_type(hasattr(fresh, "kept"))  # expect: Literal[False]
try:
    del fresh.total
except AttributeError:
    reveal_type("not there")  # expect: Literal["not there"]


# --- `hasattr` with a special name, of a builtin value: what its type defines (3.3), which `object`
# does in part.
reveal_type(hasattr(None, "__iter__"))  # expect: Literal[False]
reveal_type(hasattr(5, "__iter__"))  # expect: Literal[False]
reveal_type(hasattr(1.5, "__len__"))  # expect: Literal[False]
reveal_type(hasattr([1], "__iter__"))  # expect: Literal[True]
reveal_type(hasattr((1,), "__iter__"))  # expect: Literal[True]
reveal_type(hasattr({}, "__next__"))  # expect: Literal[False]
reveal_type(hasattr("s", "__html__"))  # expect: Literal[False]
reveal_type(hasattr("s", "__iter__"))  # expect: Literal[True]
reveal_type(hasattr(Lazy(), "__lt__"))  # expect: Literal[True]
reveal_type(hasattr(Lazy(), "__iter__"))  # expect: Literal[False]
