# The try statement, as the language reference defines it (8.4): a handler runs only when what
# the body raises matches it. `except ImportError` runs only where something in the body raises
# `ImportError`: the import system, when a module is not found, does not bind a name imported
# from it, or raises as it runs (5.3, 5.4); a `raise`; or code that is not seen. Importing a
# module that is found and has run already raises nothing.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from importlib import import_module

import other
from unseen import load, unknown_flag

# --- Nothing in the body can raise what the handler catches: it does not run.
try:
    plain = 1
except ImportError:
    plain = "handled"
reveal_type(plain)  # expect: Literal[1]

# --- A module of the project, found and run already, imported again by name.
try:
    module = import_module("other")
except ImportError:
    module = None
reveal_type(module)  # expect: module[other]

# --- A name the module binds, imported from it.
try:
    from other import X
except ImportError:
    X = None
reveal_type(X)  # expect: Literal[1]

# --- A name the module does not bind: `from` raises `ImportError`.
try:
    from other import Missing
except ImportError:
    Missing = None
reveal_type(Missing)  # expect: None

# --- A module of the project that raises `ImportError` as it runs.
try:
    import fails

    outcome = "imported"
except ImportError:
    outcome = "failed"
reveal_type(outcome)  # expect: Literal["failed"]

# --- A module outside the project: whether it is installed is not known here.
try:
    import not_installed_anywhere

    found = True
except ImportError:
    found = False
reveal_type(found)  # expect: bool


# --- A function of the project that raises it, on one path.
def need(flag):
    if flag:
        raise ImportError("not here")
    return "loaded"


try:
    needed = need(unknown_flag)
except ImportError:
    needed = None
reveal_type(needed)  # expect: Literal["loaded"] | None

# --- With `else`: it runs when nothing was raised, which is here every time.
try:
    import_module("other")
except ImportError:
    branch = "handler"
else:
    branch = "else"
reveal_type(branch)  # expect: Literal["else"]

# --- Code that is not seen may raise anything: the handler may run.
try:
    load()
    seen = "ran"
except ImportError:
    seen = "handled"
reveal_type(seen)  # expect: Literal["ran"]

# --- `except Exception` catches what any statement may raise (`MemoryError`, `RecursionError`):
# it may always run.
try:
    broad = 1
except Exception:
    broad = 2
reveal_type(broad)  # expect: Literal[1]


# --- As django makes an app's configuration: the app module imported by its dotted name, then
# asked for `default_app_config`, which it does not have.
class AppConfig:
    def __init__(self, name, module):
        self.name = name
        self.module = module

    @classmethod
    def create(cls, entry):
        try:
            module = import_module(entry)
        except ImportError:
            module = None
            mod_path, _, cls_name = entry.rpartition(".")
            if not mod_path:
                raise
        else:
            try:
                entry = module.default_app_config
            except AttributeError:
                return cls(entry, module)
            else:
                mod_path, _, cls_name = entry.rpartition(".")
        mod = import_module(mod_path)
        return getattr(mod, cls_name)


config = AppConfig.create("apps.blog")
reveal_type(config)  # expect: AppConfig
reveal_type(config.module)  # expect: module[apps.blog]


# --- A body left part way through a call (8.4, 4.3): the exception abandons the body where it
# is raised, and every store done before then stays done. Each store is done whole or not at
# all, so a handler sees each object as it was at some moment of the call.
class Options:
    def __init__(self):
        self.label = "opts"

    def expire(self):
        self.cache = {}


opts = Options()
try:
    opts.expire()
except AttributeError:
    pass
reveal_type(opts)  # expect: Options
reveal_type(opts.label)  # expect: Literal["opts"]


class Steps:
    def __init__(self):
        self.at = "start"

    def run(self, fail):
        self.at = "middle"
        if fail:
            raise KeyError("stop")
        self.at = "end"


steps = Steps()
try:
    steps.run(True)
except KeyError:
    reveal_type(steps.at)  # expect: Literal["middle"]
reveal_type(steps)  # expect: Steps
reveal_type(steps.at)  # expect: Literal["middle"]

filled = []


def fill():
    filled.append(1)
    filled.append("two")
    raise ValueError("full")


try:
    fill()
except ValueError:
    pass
reveal_type(filled)  # expect: list[int | str]
reveal_type(len(filled))  # expect: int

total = 0


def bump():
    global total
    total = 5
    raise ValueError("bumped")


try:
    bump()
except ValueError:
    pass
reveal_type(total)  # expect: Literal[5]
