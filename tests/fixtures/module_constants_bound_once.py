# A module-level name bound once to a value no operation changes, that nothing binds again,
# holds it whenever a function body runs: what fails for that value fails there.
TIMEOUT = None
PREFIX = "log"
LIMITS = (1, 2)


def timeout_seconds():
    return TIMEOUT.total_seconds()  # error: `None` has no attribute


def third_limit():
    return LIMITS[2]  # error: out of range


def prefixed(name):
    return PREFIX + "." + name  # fine


# Each of these may hold something else by the time a body runs.
_CACHE = None
HANDLER = None
for MODE in ("r", None):
    pass


def set_cache(value):
    global _CACHE
    _CACHE = value


def cached_upper():
    return _CACHE.upper()  # fine: `set_cache` may have run


def handle(event):
    return HANDLER(event)  # fine: another module may set it


def mode_upper():
    return MODE.upper()  # fine: bound in a loop


def install(module, handler):
    module.HANDLER = handler
