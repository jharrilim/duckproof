# Reading a namespace adds nothing to it, and a function that adds builtins adds those its calls name
# (4.2.2): what nothing binds is still not there.
from adds import add_builtins, look_up

add_builtins(first=1, there=2)
print(there, look_up("len"))


def reads_the_namespace(name):
    if name in globals() and "main" not in list(globals().keys()):
        return globals()[name], globals().get(name)


def misspelled(kind):
    raise VaueError(kind)  # an error


def not_a_name_it_adds():
    return first  # an error: `first` is a parameter of `add_builtins`


def asked():
    if "perhaps" in globals():
        return perhaps  # a warning: it is asked for
