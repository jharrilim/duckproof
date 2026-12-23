# Reading an attribute an object has not got raises AttributeError (3.3.2, 6.3.1), whatever may be
# set on it later or by code that is not there. What decides is what the object holds when the
# read runs: what was assigned to it, or put there by its name (`setattr`, `__dict__`, `exec`).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import argparse
import contextlib
import functools
import types


def outcome(call):
    try:
        call()
    except AttributeError:
        return "raised"
    return "read"


# Nothing sets it: the method raises, whoever calls it.
class Report:
    def render(self):
        return self.titel


reveal_type(outcome(Report().render))  # expect: Literal["raised"]


# Set after the read: the read raised by then.
class Later:
    def render(self):
        return self.title


later = Later()
try:
    later.render()
except AttributeError:
    later.title = "set"
reveal_type(later.render())  # expect: Literal["set"]


# Set by a method that has not run, then by one that has.
class Opened:
    def open(self):
        self.connection = 1

    def use(self):
        return self.connection


opened = Opened()
reveal_type(outcome(opened.use))  # expect: Literal["raised"]
opened.open()
reveal_type(opened.use())  # expect: Literal[1]


# Read in the constructor before it is set there.
class Order:
    def __init__(self):
        self.show()
        self.shown = 1

    def show(self):
        return self.shown


reveal_type(outcome(Order))  # expect: Literal["raised"]


# Set by its name, in ways that never write `object.name`: each read finds it.
class ByDict:
    def go(self):
        return self.by_dict


by_dict = ByDict()
by_dict.__dict__.update({"by_dict": 1})
reveal_type(by_dict.go())  # expect: Literal[1]


class ByVars:
    def go(self):
        return self.by_vars


by_vars = ByVars()
vars(by_vars).update(by_vars=1)
reveal_type(by_vars.go())  # expect: Literal[1]


class ByNames:
    def go(self):
        return self.by_names


def fill(target, names):
    for name in names:
        setattr(target, name, 1)


by_names = ByNames()
fill(by_names, "by_names other".split())
reveal_type(by_names.go())  # expect: Literal[1]


class ByPartial:
    def go(self):
        return self.by_partial


by_partial = ByPartial()
functools.partial(setattr, by_partial)("by_partial", 1)
reveal_type(by_partial.go())  # expect: Literal[1]


class ByType:
    def go(self):
        return self.by_type


for key, value in {"by_type": 1}.items():
    type.__setattr__(ByType, key, value)
reveal_type(ByType().go())  # expect: Literal[1]


class ByExec:
    def go(self):
        return self.by_exec


by_exec = ByExec()
exec("target.by_exec = 1", {"target": by_exec})
reveal_type(by_exec.go())  # expect: Literal[1]


class ByOption:
    def go(self):
        return self.by_option


parser = argparse.ArgumentParser()
parser.add_argument("--by-option", type=int)
reveal_type(parser.parse_args(["--by-option", "1"], namespace=ByOption()).go())  # expect: Literal[1]


# A plain function read through the class is called on any object (3.3.2.2).
class Lender:
    def go(self):
        return self.lent


class Borrower:
    lent = 1
    go = Lender.go


reveal_type(Borrower().go())  # expect: Literal[1]


class CalledOnOthers:
    def go(self):
        return self.held


reveal_type(CalledOnOthers.go(types.SimpleNamespace(held=1)))  # expect: Literal[1]


# A `with` that swallows the exception, as a `try` that catches it does.
class Guarded:
    def go(self):
        with contextlib.suppress(AttributeError):
            return self.guarded
        return "missing"


reveal_type(Guarded().go())  # expect: Literal["missing"]


# A class made as the program runs (3.3.3) has what every base it is given sets.
class Rooted:
    def __init__(self):
        self.root = 1


class Mixed:
    def go(self):
        return self.root


kinds = {"mixed": Mixed}


def made_by_type(cls):
    return type("Made", (cls, Rooted), {})


def made_by_statement(cls):
    class Made(cls, Rooted):
        pass

    return Made


reveal_type(made_by_type(kinds["mixed"])().go())  # expect: Literal[1]
reveal_type(made_by_statement(kinds["mixed"])().go())  # expect: Literal[1]
reveal_type(outcome(Mixed().go))  # expect: Literal["raised"]
