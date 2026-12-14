# A class built on `classmethod` or `staticmethod` (Library Reference, the builtins; data model
# 3.3.2.2): its objects are class or static methods, holding the function they were made with
# as `__func__`. Read through a class or an object, one gives that function bound to the class
# (a class method) or the function itself (a static method), by the `__get__` it inherits,
# unless the class defines a `__get__` of its own, which runs instead and may hand on to the
# inherited one through `super()`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Marked(classmethod):
    pass


class Uses(object):
    @Marked
    def make(cls):
        return cls

    def __init__(self):
        self.ready = True


reveal_type(Uses.make() is Uses)  # expect: Literal[True]
reveal_type(Uses().make() is Uses)  # expect: Literal[True]
reveal_type(Uses.__dict__["make"].__func__(Uses) is Uses)  # expect: Literal[True]


class Loose(staticmethod):
    pass


class Holder(object):
    @Loose
    def twice(x):
        return x * 2


reveal_type(Holder.twice(4))  # expect: Literal[8]
reveal_type(Holder().twice(5))  # expect: Literal[10]

# --- A `__get__` of its own, handing on through `super()`, as django's `classonlymethod`.


class classonlymethod(classmethod):
    def __get__(self, instance, cls=None):
        if instance is not None:
            raise AttributeError("This method is available only on the class.")
        return super(classonlymethod, self).__get__(instance, cls)


class View(object):
    template = "base"

    @classonlymethod
    def as_view(cls, **initkwargs):
        return (cls.template, initkwargs)


class Detail(View):
    template = "detail"


reveal_type(View.as_view()[0])  # expect: Literal["base"]
reveal_type(Detail.as_view(size=2)[0])  # expect: Literal["detail"]
reveal_type(Detail.as_view(size=2)[1]["size"])  # expect: Literal[2]
reveal_type(hasattr(View(), "as_view"))  # expect: Literal[False]
