# An assignment to an attribute (7.2) changes the one object its target is: where which object
# that is depends on the path taken, each object it may be holds either the value assigned or
# what it held before. The object that was held before is not changed by no longer being held
# (3.1): whatever else holds it, or may still hold it, finds it as it was.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os

unsure = os.environ.get("NOT_SET_ANYWHERE")


class Registry(object):
    def __init__(self):
        self.models = {}
        self.ready = False


class Options(object):
    def __init__(self, apps):
        self.apps = apps


class Field(object):
    opts = None

    def contribute(self, options):
        self.opts = options


# --- What either held before is as it was.
apps = Registry()
a, b = Field(), Field()
a.opts = Options(apps)
b.opts = Options(apps)
(a if unsure else b).opts = None
reveal_type(apps.models)  # expect: dict[Never, Never]
reveal_type(apps.ready)  # expect: Literal[False]

# And can still be changed through the one that holds it.
apps = Registry()
a, b = Field(), Field()
a.opts = Options(apps)
b.opts = Options(apps)
(a if unsure else b).opts = None
if a.opts is not None:
    a.opts.apps.ready = True
reveal_type(apps.ready)  # expect: bool

# --- The value assigned is as it was, too.
apps = Registry()
a, b = Field(), Field()
(a if unsure else b).opts = Options(apps)
reveal_type(apps.models)  # expect: dict[Never, Never]
reveal_type(apps.ready)  # expect: Literal[False]

# --- What each holds: the value assigned, or what it held.
a, b = Field(), Field()
a.opts = "before a"
b.opts = "before b"
(a if unsure else b).opts = "after"
reveal_type(a.opts)  # expect: Literal["after"] | Literal["before a"]
reveal_type(b.opts)  # expect: Literal["after"] | Literal["before b"]

# Another object altogether keeps what it holds.
c = Field()
c.opts = "c"
(a if unsure else b).opts = "again"
reveal_type(c.opts)  # expect: Literal["c"]

# --- Assigned where the object held nothing of its own.
a, b = Field(), Field()
(a if unsure else b).opts = "after"
reveal_type(a.opts)  # expect: Literal["after"] | None
reveal_type(b.opts)  # expect: Literal["after"] | None

# --- A chosen object that is held in a collection, each in turn (as the fields of a model are
# given its options).
apps = Registry()
options = Options(apps)
fields = {"one": Field(), "two": Field()}
for field in fields.values():
    field.contribute(options)
reveal_type(apps.models)  # expect: dict[Never, Never]
reveal_type(fields["one"].opts is options)  # expect: Literal[True]

# Held in a list that has any number of them.
apps = Registry()
options = Options(apps)
pending = []
for name in os.listdir("."):
    for field in fields.values():
        pending.append(field)
for field in fields.values():
    field.contribute(options)
reveal_type(apps.models)  # expect: dict[Never, Never]
reveal_type(apps.ready)  # expect: Literal[False]

# --- One of any number of objects made in one place, given another value.
apps = Registry()
made = []
for name in os.listdir("."):
    field = Field()
    field.contribute(Options(apps))
    made.append(field)
made[0].opts = None
reveal_type(apps.ready)  # expect: Literal[False]
made[-1].contribute(Options(apps))
reveal_type(apps.ready)  # expect: Literal[False]
made[-1].opts.apps.ready = True
reveal_type(apps.ready)  # expect: bool

# --- A function held before: it may still be called from there, and only then does what it does.
apps = Registry()


def ready():
    apps.ready = True


a, b = Field(), Field()
a.opts = ready
b.opts = ready
(a if unsure else b).opts = None
reveal_type(apps.ready)  # expect: Literal[False]
if a.opts:
    a.opts()
reveal_type(apps.ready)  # expect: bool
