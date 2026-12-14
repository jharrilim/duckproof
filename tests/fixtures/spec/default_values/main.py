# Default parameter values, as the language reference defines them (8.7): each is evaluated
# once, from left to right, when the `def` (or `lambda`) runs, and that same value is what every
# call that does not pass the argument gets.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import global_settings


class Config(object):
    pass


def helper():
    return "helped"


# --- A module, a class, a function, a tuple: what the `def` evaluated.
def module_default(settings=global_settings):
    return settings


def class_default(kind=Config):
    return kind


def function_default(callback=helper):
    return callback()


def tuple_default(pair=(Config, helper)):
    return pair


reveal_type(module_default())  # expect: module[global_settings]
reveal_type(module_default().LOGGING_CONFIG)  # expect: Literal["logging.config.dictConfig"]
reveal_type(class_default())  # expect: type[Config]
reveal_type(function_default())  # expect: Literal["helped"]
reveal_type(tuple_default()[0])  # expect: type[Config]

# Passed, the argument is used instead.
class Passed(object):
    pass


reveal_type(class_default(Passed))  # expect: type[Passed]


# --- Evaluated when the `def` runs: a name bound again later does not change it.
limit = 1


def bounded(n=limit):
    return n


limit = 2
reveal_type(bounded())  # expect: Literal[1]


# --- Each run of a `def` evaluates its defaults then.
def make(value):
    def inner(given=value):
        return given

    return inner


reveal_type(make(Config)())  # expect: type[Config]
reveal_type(make(helper)()())  # expect: Literal["helped"]


# --- A mutable default is one object, shared by every call.
def collect(item, into=[]):
    into.append(item)
    return into


collect(1)
reveal_type(len(collect(2)))  # expect: Literal[2]


# --- As django configures its settings: a holder whose `__getattr__` reads what it was not
# given from the defaults module, given by default.
class UserSettingsHolder(object):
    def __init__(self, default_settings):
        self.default_settings = default_settings

    def __getattr__(self, name):
        return getattr(self.default_settings, name)


class LazySettings(object):
    def __init__(self):
        self._wrapped = None

    def configure(self, default_settings=global_settings, **options):
        holder = UserSettingsHolder(default_settings)
        for name, value in options.items():
            setattr(holder, name, value)
        self._wrapped = holder

    def __getattr__(self, name):
        return getattr(self._wrapped, name)


settings = LazySettings()
settings.configure(INSTALLED_APPS=["tests.basic"])
reveal_type(settings.LOGGING_CONFIG)  # expect: Literal["logging.config.dictConfig"]
reveal_type(settings.DEBUG)  # expect: Literal[False]

# --- An object of the program as a default, as django's `create_permissions(...,
# apps=global_apps)`: the `def` keeps it, and what is known of it stays known.


class Registry(object):
    def __init__(self):
        self.ready = False


global_apps = Registry()


def create_permissions(app_label, apps=global_apps):
    return apps.ready


def populate(apps=global_apps):
    apps.ready = True


reveal_type(global_apps.ready)  # expect: Literal[False]
reveal_type(create_permissions("auth"))  # expect: Literal[False]
populate()
reveal_type(global_apps.ready)  # expect: Literal[True]
reveal_type(create_permissions("auth", Registry()))  # expect: Literal[False]


def shared(found={}):
    return found


reveal_type(shared() is shared())  # expect: Literal[True]

# --- Read through `__defaults__`, a default may be changed there.


def holder(box=[]):
    return box


holder.__defaults__[0].append(5)
reveal_type(len(holder()))  # expect: Literal[1]
