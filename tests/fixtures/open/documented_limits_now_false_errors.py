# COVERAGE.md lists these as "known limits that could still give a wrong answer, with no repro
# yet". Since reading an attribute of exactly `None` became an error, and calls are followed,
# each of them now gives a false ERROR, not just a stale type.
import sys

a = None; b = None; c = None; d = None; e = None


class Meta(type):
    def __call__(cls, *args):                 # a metaclass method is not run
        global a
        a = sys
        return super().__call__(*args)

    def __instancecheck__(cls, obj):
        global b
        b = sys
        return True


class Thing(metaclass=Meta):
    pass


Thing()
a.argv                                        # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine
isinstance(1, Thing)
b.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


def loaded():
    global c
    c = sys
    return int


def convert(value: loaded()):                 # a call inside an annotation is not evaluated
    return value


c.argv                                        # pycheck: error[type::missing-attribute].  Python: fine

globals()["d"] = sys
d.argv                                        # pycheck: error[type::missing-attribute].  Python: fine

exec("e = sys")
e.argv                                        # pycheck: error[type::missing-attribute].  Python: fine
