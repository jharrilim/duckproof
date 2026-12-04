from loader import populate, start, lock, register, subscribe


class Config:
    pass


class Job:
    def __init__(self):
        self.state = "new"


# A function we cannot see may do anything to its arguments, so nothing is assumed about
# them afterwards.
config = Config()
populate(config)
config.name

# Unless it is a builtin known to leave them alone.
job = Job()
print(job)
reveal_type(job.state)

# The same goes for anything a statement that is not modelled reads, if it can run code.
with lock:
    start(job)
reveal_type(job.state)

# Every copy of the object is affected, however it is reached.
first = Job()
second = first
jobs = [first]
populate(jobs[0])
reveal_type(second.state)


# A generator's body runs later, if at all.
def lazily_finish(job):
    job.state = "done"
    yield job


third = Job()
lazily_finish(third)
reveal_type(third)


# A function we do not evaluate may still run. What its body changes outside itself is
# forgotten: here from its definition on, since a decorator may call it at any time.
class State:
    def __init__(self):
        self.ready = False


state = State()


@register
def prepare():
    state.ready = "yes"
    state.extra = 1


reveal_type(state)
state.extra


# An object's attributes can be changed through its `__dict__`.
class Options:
    def __init__(self, **options):
        self.__dict__.update(options)


options = Options(name="x")
options.name


# A class attribute assigned after the class body holds what it was given, on that path.
class Settings:
    debug = False


settings = Settings()
Settings.debug = "verbose"
reveal_type(settings.debug)


# A function held by code we cannot see may run at any time, so the names its body reaches are
# never trusted: not even for an object created after the function was defined.
@register
def finish():
    later.ready = "yes"


later = State()
reveal_type(later)

# Passing a function to such code has the same effect as decorating it.
events = State()


def on_event():
    events.ready = "fired"


subscribe(on_event)
reveal_type(events)
events = State()
reveal_type(events)

# So does reaching the object through another function.
audit = State()


def mark_audit():
    audit.ready = "audited"


@register
def handler():
    mark_audit()


reveal_type(audit)

# A name such a function rebinds is unknown, whatever is assigned to it.
mode = "idle"


@register
def switch():
    global mode
    mode = "busy"


reveal_type(mode)
mode = "reset"
reveal_type(mode)

# A function that a statement we do not model calls may have run by the time it ends. That
# does not make its names untrustworthy afterwards.
progress = State()


def advance():
    progress.ready = "advanced"


with lock:
    advance()
reveal_type(progress)
progress = State()
reveal_type(progress.ready)

# An object none of those functions reach is unaffected.
untouched = State()
reveal_type(untouched.ready)


# Handing over an object hands over its methods.
shared = State()


class Listener:
    def fire(self):
        shared.ready = "fired"


subscribe(Listener())
shared = State()
reveal_type(shared)


# An object held in a class attribute is shared by every instance and can be changed through
# the class: it is one object, followed as any other is, whichever way it is reached.
class Registry:
    default = State()
    names = ["first"]


registry = Registry()
Registry.default.ready = "set through the class"
reveal_type(registry.default)
reveal_type(registry.names)
