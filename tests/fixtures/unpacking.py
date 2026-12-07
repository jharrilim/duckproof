# `*` and `**` in a call or a display unpack what the value is found to be as it runs: a tuple,
# list or `range` of known items passes or holds those, in order, and a dict of known keys
# passes them as keywords, or puts them in a dict. Before, a call was followed with what it
# unpacked only where everything else it was passed was a name or a constant, and a display
# with `*` or `**` was `Unknown`.
import os


def area(width, height, unit="m"):
    return "%d%s" % (width * height, unit)


def double(x):
    return x * 2


# Something else passed runs code: the call is followed all the same.
sizes = (4, 5)
reveal_type(area(double(2), *sizes[1:]))
reveal_type(area(*range(2, 4)))


# Options taken apart before they are handed on.
def route(rule, **options):
    options.pop("endpoint", rule)
    return area(double(1), *[2], **options)


reveal_type(route("r", unit="cm"))
route("r", depth=3)


# Defaults the caller's keywords are added to.
class Field(object):
    def formfield(self, **kwargs):
        defaults = {"width": 2}
        defaults.update(kwargs)
        return area(height=len("ab"), **defaults)


reveal_type(Field().formfield(unit="x"))
Field().formfield(widht=3)


# `*args` used for more than handing on.
def first(*args):
    if len(args) > 2:
        return None
    return area(*args)


reveal_type(first(3, 4))

# What a dict whose keys are not known passes: any keyword, each maybe.
reveal_type(area(**dict(os.environ)))

# Displays.
head = (1, "a")
names = ["x", "y"]
reveal_type([0, *head])
reveal_type((*names, "z"))
reveal_type({*names, "z"})
reveal_type((*sorted(names), 1))
defaults = {"width": 1, "unit": "m"}
merged = {**defaults, "unit": "cm"}
reveal_type(merged["unit"])
reveal_type({**dict(os.environ), "a": 1})
[*5]
