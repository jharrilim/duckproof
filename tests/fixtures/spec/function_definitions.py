# Function definitions, as the Python language reference defines them (8.7): executing a
# `def` binds the name to a function object and runs none of its body. What the body would do
# happens when, and each time, the function is called. Default values and decorators are
# evaluated where the `def` is, once.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. `unseen`
# is a module the checker cannot see: code it does not follow.
from unseen import mutate, register


class Box(object):
    size = 1

    def __init__(self):
        self.refs = {}
        self.label = "box"


box = Box()


# --- A body handing things to code not followed: nothing is handed until it runs.
def hand_over():
    mutate(Box)
    mutate(box)


reveal_type(Box.size)  # expect: Literal[1]
reveal_type(box.label)  # expect: Literal["box"]


# --- A body setting attributes by names not known, or reading them: nothing is set or read.
def set_by_names(names):
    for name in names:
        setattr(Box, name, None)
        setattr(box, name, getattr(box, name))


reveal_type(Box.size)  # expect: Literal[1]
reveal_type(box.label)  # expect: Literal["box"]


# --- A method doing so, never called.
class Holder(object):
    def __init__(self):
        self.value = "held"

    def relink(self, names):
        for name in names:
            setattr(self, name, getattr(self, name))


holder = Holder()
reveal_type(holder.value)  # expect: Literal["held"]


# --- A body registering a function with code not followed: nothing is registered, so the
# function cannot have run either.
count = 0


def bump():
    global count
    count = count + 1


def setup():
    register(bump)


reveal_type(count)  # expect: Literal[0]


# --- Called, the body runs, and does what it does each time.
def grow():
    Box.size = Box.size + 1


grow()
reveal_type(Box.size)  # expect: Literal[2]
grow()
reveal_type(Box.size)  # expect: Literal[3]


# --- Default values and decorators are evaluated where the `def` is, once.
made = []


def make(tag):
    made.append(tag)
    return tag


def decorate(function):
    made.append("decorated")
    return function


@decorate
def with_default(value=make("default")):
    return value


reveal_type(made)  # expect: list[Literal["default"] | Literal["decorated"]]
reveal_type(len(made))  # expect: Literal[2]
reveal_type(with_default())  # expect: Literal["default"]
reveal_type(len(made))  # expect: Literal[2]
