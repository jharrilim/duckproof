from loader import populate, start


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


# A class attribute assigned after the class body is unknown from then on.
class Settings:
    debug = False


settings = Settings()
Settings.debug = "verbose"
reveal_type(settings.debug)
