# A module that reaches into `sys.modules` may be given names through it, but rarely is: a name
# nothing binds is still reported there, as a warning. Found in bottle, whose import hook puts
# the modules it makes in `sys.modules`.
import sys


def load(name):
    if name in sys.modules:
        return sys.modules[name]
    return __import__(name)


def greet(text):
    return shout(text)  # warning: `shout` is not defined


# Set through `sys.modules` by a name written out: nothing is said.
def install(name):
    sys.modules[name].helper = len


def count(items):
    return helper(items)
