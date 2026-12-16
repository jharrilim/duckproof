# Decorators (8.7 for functions, 8.8 for classes): the expressions are evaluated when the
# definition runs, in the scope that contains it, from the first to the last and before the
# defaults; what they give is then applied from the last to the first, to the function or class
# itself, and the name is bound once, to what the first gives.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
order = []


def note(name, value=None):
    order.append(name)
    return value


def marked(text):
    order.append(text)

    def apply(function):
        order.append("apply " + text)
        return function

    return apply


# The name in the decorator is what it was before the definition: here, the function of the module.
def rule(**kept):
    def apply(function):
        return function

    return apply


class Machine:
    @rule(x=1)
    def rule(self, x):
        return x + 1


reveal_type(Machine().rule(3))  # expect: Literal[4]


# The same at module level, for a function and for a class, where the name is bound again.
def twice(function):
    def run(value):
        return function(function(value))

    return run


@twice
def twice(value):
    return value * 2


reveal_type(twice(3))  # expect: Literal[12]


def Box(cls):
    cls.size = 5
    return cls


@Box
class Box:
    pass


reveal_type(Box.size)  # expect: Literal[5]


# In the order written, then applied in the other, with the defaults in between.
@marked("first")
@marked("second")
def ordered(value=note("default", 7)):
    return value


reveal_type(order[0])  # expect: Literal["first"]
reveal_type(order[1])  # expect: Literal["second"]
reveal_type(order[2])  # expect: Literal["default"]
reveal_type(order[3])  # expect: Literal["apply second"]
reveal_type(order[4])  # expect: Literal["apply first"]
reveal_type(ordered())  # expect: Literal[7]


# Before the bases too.
order = []


def wrap(cls):
    return cls


@note("decorator", wrap)
class Based(note("base", object)):
    pass


reveal_type(order[0])  # expect: Literal["decorator"]
reveal_type(order[1])  # expect: Literal["base"]


# While the decorators are applied the name is not bound to the new function yet.
def current(function):
    return lambda: handler(1)


def handler(value):
    return value + 10


before = handler


def keep_old(function):
    old = handler

    def run(value):
        return old(value), function(value)

    return run


@keep_old
def handler(value):
    return value + 20


reveal_type(handler(1))  # expect: tuple[Literal[11], Literal[21]]


# A property's setter is looked up on what the name held, through the decorator.
class Sized:
    def __init__(self):
        self.kept = 1

    @property
    def size(self):
        return self.kept

    @size.setter
    def size(self, value):
        self.kept = value * 2


sized = Sized()
sized.size = 4
reveal_type(sized.size)  # expect: Literal[8]


# A name that is not bound yet cannot decorate what binds it.
try:

    @unbound
    def unbound(value):
        return value

except NameError:
    unbound = None
reveal_type(unbound)  # expect: None


# In a function, the name may be a parameter of it, read before the definition binds it.
def plus_one(function):
    return lambda value: function(value) + 1


def build(change):
    @change
    def change(value):
        return value * 10

    return change


reveal_type(build(plus_one)(2))  # expect: Literal[21]


# Each run of the enclosing function evaluates them again, one inside another included.
def counted(amount):
    def apply(function):
        return lambda: function() + amount

    return apply


def nested(depth):
    @counted(depth)
    def total():
        if depth == 1:
            return 0
        return nested(depth - 1)

    return total()


reveal_type(nested(1))  # expect: Literal[1]
reveal_type(nested(2))  # expect: Literal[3]


# What is made is bound to nothing while the decorators are applied: `late` is not there yet.
def late_user(function):
    try:
        late
    except NameError:
        return "not yet"
    return "there"


@late_user
def late():
    pass


reveal_type(late)  # expect: Literal["not yet"]


# One that raises leaves the name as it was.
def failing(function):
    raise ValueError


kept = 1
try:

    @failing
    def kept():
        pass

except ValueError:
    pass
reveal_type(kept)  # expect: Literal[1]


# A method of an object the module holds keeps what it is given.
class Registry:
    def __init__(self):
        self.held = {}

    def add(self, function):
        self.held[function.__name__] = function
        return function


registry = Registry()


@registry.add
def registered():
    return "found"


reveal_type(registry.held["registered"]())  # expect: Literal["found"]
reveal_type(registered())  # expect: Literal["found"]

functions = []


@functions.append
def appended():
    return 6


reveal_type(appended)  # expect: None
reveal_type(functions[0]())  # expect: Literal[6]
