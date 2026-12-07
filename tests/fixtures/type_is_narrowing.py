# `type(x) is C`, `type(x) == C` and their negations narrow `x` to what is of `C` itself, a
# subclass not counting, or to what is not: a class of the project or a builtin class. What is
# taken on trust from an annotation may be of a subclass, and is kept. Before, they narrowed
# nothing.
import os


class Base(object):
    pass


class Sub(Base):
    pass


value = 1 if os.environ.get("A") else "one"
if type(value) is int:
    reveal_type(value)
else:
    reveal_type(value)
if type(value) == str:
    reveal_type(value)
thing = Base() if os.environ.get("B") else Sub()
if type(thing) is Base:
    reveal_type(thing)
if type(thing) is not Sub:
    reveal_type(thing)
if isinstance(thing, Base):
    reveal_type(thing)
