# A name that nothing binds where Python would look for it raises `NameError` when it is read.
import sys
from unseen import helper  # code the checker cannot see

def total(values):
    return sum(values)


reveal_type(total([1, 2]))
totl([1])                             # error: misspelled


# A binding anywhere it could come from counts, before or after, on any path.
def late():
    return defined_below


defined_below = 1
late()

if sys.platform == "win32":
    separator = "\\"
else:
    separator = "/"
print(separator)

# Builtins, and those of Python 2 on a path Python 3 does not take.
print(len("abc"), __name__)
if sys.version_info[0] == 2:
    text_type = unicode

# A `try` that catches `NameError` may be relying on it.
try:
    missing_helper()
except NameError:
    pass


# A function sees the names of the functions around it, not of a class around it.
class Settings:
    debug = False
    level = 1 if debug else 2         # a class body sees its own names

    def show(self):
        return debug                  # error: a method does not see the class's names

    def show_level(self):
        return Settings.level


def outer():
    prefix = ">"

    def inner(text):
        return prefix + text + suffix   # error: `suffix` is bound nowhere

    return inner


def configure():
    global configured
    configured = True


configure()
print(configured)

# What a comprehension, `:=`, `except`, `with` and `match` bind.
squares = [n * n for n in range(3)]
if any((found := n) > 1 for n in [1, 2]):
    print(found)
try:
    raise ValueError("x")
except ValueError as problem:
    print(problem)
match [1, 2]:
    case [first, *rest]:
        print(first, rest)
scale = lambda x, by=2: x * by
print(scale(3))
temporary = 1
del temporary


# A parameter's annotation is evaluated where the function is defined.
class Node:
    class Kind:
        pass

    def visit(self, kind: Kind) -> "Node":
        return self


def link(node: Nod):                  # error: misspelled, and evaluated when `def` runs
    return node


def local_note():
    value: Undefined = 1              # never evaluated in a function body
    return value


print(local_note())
print(helper)
