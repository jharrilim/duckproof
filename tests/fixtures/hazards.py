# Each section is a case the checker once answered wrongly. The answers here are either what
# Python does or `Unknown`.
from elsewhere import unknown_flag


class Box:
    def __init__(self):
        self.v = 1


class Empty:
    pass


# A closure keeps its state between calls after the enclosing function has returned.
def make_counter():
    count = 0

    def increment():
        nonlocal count
        count += 1
        return count

    return increment


counter = make_counter()
counter()
reveal_type(counter())


# Closures defined together share what they close over.
def make_cell():
    held = None

    def put(value):
        nonlocal held
        held = value

    def get():
        return held

    return put, get


put, get = make_cell()
put(5)
reveal_type(get())


# `*args` and `**kwargs` are names of the function, whatever else has those names.
args = 1
kwargs = 2


def collect(*args, **kwargs):
    for arg in args:
        pass
    return args


reveal_type(collect(2, 3))


def first_of(*boxes):
    boxes[0].v = "through star"


starred = Box()
first_of(starred)
reveal_type(starred.v)

# `+=` on a list changes the list every name refers to.
letters = [1]
same_letters = letters
letters += ["s"]
reveal_type(same_letters)


# A statement that is not modelled, in a method that is called: what it assigns is not known.
class Lazy:
    def __init__(self):
        self.v = 1

    def setup(self):
        self.a, self.b = 1, 2

    def retry(self):
        try:
            self.v = "s"
        except Exception:
            pass


lazy = Lazy()
lazy.setup()
lazy.a
lazy.retry()
reveal_type(lazy.v)


def clear(box):
    del box.v


cleared = Box()
clear(cleared)
reveal_type(hasattr(cleared, "v"))

# An object reached through an expression that is not modelled, or through a builtin that hands
# back its argument's elements, is still the same object.
sliced = Box()
boxes = [sliced]
boxes[:][0].v = "slice"
reveal_type(sliced.v)

looped = Box()
for box in reversed([looped]):
    box.v = "reversed"
    box.new = 1
reveal_type(looped.v)
looped.new

listed = Box()
for box in list([listed]):
    box.v = "listed"
reveal_type(listed.v)


# A property with a setter, `__setattr__`, and other hooks decide what an assignment stores.
class Doubled:
    def __init__(self):
        self._v = 0

    @property
    def v(self):
        return self._v

    @v.setter
    def v(self, value):
        self._v = value * 2


doubled = Doubled()
doubled.v = 5
reveal_type(doubled)


class Wrapping:
    def __setattr__(self, name, value):
        object.__setattr__(self, name, [value])


wrapping = Wrapping()
wrapping.x = 1
reveal_type(wrapping)


class Intercepting:
    x = 1

    def __getattribute__(self, name):
        return "intercepted"


reveal_type(Intercepting().x)


# A class attribute can be assigned through an instance's type.
class Tally:
    count = 0

    def bump(self):
        type(self).count = "x"

    def bump_again(self):
        self.__class__.count = "y"


tally = Tally()
tally.bump()
reveal_type(tally.count)


# `__new__`, `__init_subclass__` and a metaclass decide what a class is and what calling it gives.
class Preset:
    def __new__(cls, a):
        made = object.__new__(cls)
        made.pre = a
        return made


Preset(1).pre


class Registered:
    def __init_subclass__(cls):
        cls.marker = "set"


class Sub(Registered):
    pass


Sub().marker


class Meta(type):
    def __call__(cls):
        return "meta"


class Made(metaclass=Meta):
    pass


reveal_type(Made())


# Assigning `__class__` makes the object something else.
class One:
    def who(self):
        return 1


class Two:
    def who(self):
        return "two"


changed = One()
changed.__class__ = Two
reveal_type(changed.who())


# An attribute a function sets before reading it is not required of the caller.
def initialise(target):
    target.x = 1
    return target.x


initialise(Empty())


def prepare(target):
    target.x = 1


def prepared(target):
    prepare(target)
    return target.x


prepared(Empty())
reveal_type(prepared)


# Rebinding `self` in a method does not make the caller's object the other one.
class Swapper:
    def __init__(self):
        self.v = 1

    def swap(self, other):
        self, other = other, self
        self.v = "swapped"


left = Swapper()
right = Swapper()
left.swap(right)
reveal_type(left.v)

# A list can grow while it is being looped over.
work = [1]
for entry in work:
    if len(work) < 3:
        work.append("s")
reveal_type(entry)


# An attribute assigned on only some paths through `__init__` may or may not be there.
class Maybe:
    def __init__(self):
        if unknown_flag:
            self.a = 1


maybe = Maybe()
reveal_type(hasattr(maybe, "a"))
maybe.a


# A function can be redefined after the functions that call it.
def later(a):
    return a


def caller():
    return later(1, 2)


def later(a, b):
    return b


reveal_type(caller())


# `__eq__` decides what `== None` means.
class Agreeable:
    def __eq__(self, other):
        return True


reveal_type(Agreeable() == None)


# `self.__name` is private to the class it is written in.
class Base:
    def __init__(self):
        self.__private = 1

    def get(self):
        return self.__private


class Derived(Base):
    def __init__(self):
        super().__init__()
        self.__private = "derived"


reveal_type(Derived().get())
Base()._Base__private


# A list that may have been emptied has no elements to complain about.
def use_all(items):
    for item in items:
        item.x


emptied = [Empty()]
emptied.pop()
use_all(emptied)

# The body of a loop over nothing does not run.
for nothing in []:
    1 / 0

# A decorator defined here is called, and what it returns is what the name holds.
decorated = 1


def decorate(function):
    global decorated
    decorated = "yes"
    return function


@decorate
def plain():
    return 1


reveal_type(decorated)
reveal_type(plain())

# An integer too large for a float to hold exactly is not compared as one.
reveal_type(9007199254740993 == 9007199254740992.0)
reveal_type(9007199254740993 / 3)
