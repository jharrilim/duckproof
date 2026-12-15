# `setattr(cls, name, value)` with a name worked out at run time, as Python defines it: the value
# goes in the class's namespace under that name (data model 3.3.2), and runs only where something
# reads that name and calls it, or an operation looks it up as its special method. Where
# `hasattr(cls, name)` was false just before, the name is one the class did not have, so the value
# adds an attribute and replaces none.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
state = {"ran": False}


def run(text):
    state["ran"] = True
    return text.upper()


def make_method(name):
    def method(self):
        return getattr(run(self.text), name)()

    return method


class Proxy(object):
    def __init__(self, text):
        self.text = text

    def own(self):
        return "own"


# --- Names a class does not have, worked out at run time, each guarded by `hasattr`.
for name in str.__dict__.keys():
    if hasattr(Proxy, name):
        continue
    setattr(Proxy, name, make_method(name))

# Nothing has run yet: setting a value runs nothing.
reveal_type(state["ran"])  # expect: Literal[False]

proxy = Proxy("text")
reveal_type(state["ran"])  # expect: Literal[False]

# What the class had is as it was.
reveal_type(proxy.own())  # expect: Literal["own"]
reveal_type(proxy.text)  # expect: Literal["text"]
reveal_type(state["ran"])  # expect: Literal[False]

# A name it was given runs the value set under it.
reveal_type(proxy.lower())  # expect: Literal["text"]
reveal_type(state["ran"])  # expect: Literal[True]


# --- So does an operation whose special method it was given.
class Sized(object):
    pass


def size(self):
    state["sized"] = True
    return 3


for name in ["__len__"]:
    if hasattr(Sized, name):
        continue
    setattr(Sized, name, size)

reveal_type(len(Sized()))  # expect: Literal[3]


# --- A name the class has is not replaced when the guard skips it.
class Kept(object):
    def upper(self):
        return "kept"


for name in str.__dict__.keys():
    if hasattr(Kept, name):
        continue
    setattr(Kept, name, make_method(name))

reveal_type(Kept().upper())  # expect: Literal["kept"]


# --- As django makes lazy strings: a proxy class prepared the first time one is made, whose
# methods call the function only when one of them is called.
settings = {"configured": True}


def translate(text):
    settings["configured"] = False
    return text.upper()


def lazy(func, *resultclasses):
    class __proxy__(object):
        __prepared = False

        def __init__(self, args):
            self.__args = args
            if not self.__prepared:
                self.__prepare_class__()
            self.__prepared = True

        @classmethod
        def __prepare_class__(cls):
            for resultclass in resultclasses:
                for type_ in resultclass.mro():
                    for method_name in type_.__dict__.keys():
                        if hasattr(cls, method_name):
                            continue
                        meth = cls.__promise__(method_name)
                        setattr(cls, method_name, meth)

        @classmethod
        def __promise__(cls, method_name):
            def __wrapper__(self, *args, **kw):
                res = func(*self.__args)
                return getattr(res, method_name)(*args, **kw)

            return __wrapper__

    def __wrapper__(*args):
        return __proxy__(args)

    return __wrapper__


gettext_lazy = lazy(translate, str)
label = gettext_lazy("name")
reveal_type(settings["configured"])  # expect: Literal[True]
reveal_type(label.lower())  # expect: Literal["name"]
reveal_type(settings["configured"])  # expect: Literal[False]


# --- What a builtin class's `mro()` is, and the names its `__dict__` gives: a class given values
# under those names may have them under no other, so an attribute it holds that has
# `__set_name__` is not one of them, nor is a `__call__`.
reveal_type(str.mro() == [str, object])  # expect: Literal[True]
reveal_type(bool.mro() == [bool, int, object])  # expect: Literal[True]


class StrProxy(object):
    pass


for type_ in str.mro():
    for method_name in type_.__dict__.keys():
        if hasattr(StrProxy, method_name):
            continue
        setattr(StrProxy, method_name, make_method(method_name))


class Holder(object):
    description = StrProxy()

    def kind(self):
        return "holder"


reveal_type(Holder().kind())  # expect: Literal["holder"]
reveal_type(hasattr(StrProxy(), "__set_name__"))  # expect: Literal[False]
reveal_type(callable(StrProxy()))  # expect: Literal[False]


# --- The object is any expression (Library Reference, `setattr`), worked out once, before the
# name and the value.
class Options(object):
    def __init__(self, model):
        self.model = model


class Model(object):
    pass


class Descriptor(object):
    def __init__(self, held):
        self.held = held


class Held(object):
    def __init__(self):
        self.known = "kept"


Model.options = Options(Model)
models = {"m": Model}
held = Held()
order = []


def name_of(suffix):
    return "a" + suffix


def target():
    order.append("object")
    return Model


def named(name):
    order.append("name")
    return name


def valued(value):
    order.append("value")
    return value


setattr(Model.options.model, name_of("1"), Descriptor(held))
reveal_type(Model.a1.held.known)  # expect: Literal["kept"]
setattr(models["m"], name_of("2"), Descriptor(held))
reveal_type(Model.a2.held.known)  # expect: Literal["kept"]
setattr(Model.options, name_of("3"), Descriptor(held))
reveal_type(Model.options.a3.held.known)  # expect: Literal["kept"]
setattr(target(), named(name_of("4")), valued("four"))
reveal_type(Model.a4)  # expect: Literal["four"]
reveal_type(order == ["object", "name", "value"])  # expect: Literal[True]
setattr(target(), "a5", valued("five"))
reveal_type(Model.a5)  # expect: Literal["five"]
reveal_type(order[3:] == ["object", "value"])  # expect: Literal[True]
setattr(Model if held else None, name_of("6"), "six")
reveal_type(Model.a6)  # expect: Literal["six"]

# --- `getattr`, `hasattr` and `delattr` of the same.
reveal_type(getattr(Model.options.model, name_of("4")))  # expect: Literal["four"]
reveal_type(getattr(models["m"], name_of("9"), "default"))  # expect: Literal["default"]
reveal_type(hasattr(Model.options.model, name_of("4")))  # expect: Literal[True]
delattr(Model.options.model, name_of("4"))
reveal_type(hasattr(models["m"], name_of("4")))  # expect: Literal[False]
reveal_type(len(order))  # expect: Literal[5]
reveal_type(held.known)  # expect: Literal["kept"]
