# "A failure that one of its handlers catches is not reported, and the body ends there"
# holds only at the top level of the `try` body: `infer_try_body` (infer/flow.rs) checks
# `self.caught` between the body's own statements, but a `with`, an `if` whose test is known,
# or an inner `try`/`finally` around the failing statement goes on inferring the statements
# after it, and reports what fails there. In a function, that becomes a `failing-call` at a
# call that does not fail.
#
# was: error[type::index-out-of-range] at lines 22, 30 and 38;
#          error[type::failing-call] at line 55 ("this call fails: index 3 is out of range").
# Python:  every statement runs without raising: the AttributeError comes first and is caught.
import threading

lock = threading.Lock()
config = None          # not configured yet
limits = (1, 2)
DEBUG = True


try:
    with lock:
        timeout = config.timeout          # AttributeError, caught below
        retries = limits[5]               # error reported; never runs
except AttributeError:
    timeout = retries = 0


try:
    if DEBUG:
        level = config.level              # AttributeError, caught below
        default = limits[7]               # error reported; never runs
except AttributeError:
    level = default = 0


try:
    try:
        host = config.host                # AttributeError, caught below
        port = limits[9]                  # error reported; never runs
    finally:
        print("cleanup")
except AttributeError:
    host = port = None


def load(cfg, opts):
    try:
        with lock:
            name = cfg.name               # AttributeError for cfg=None, caught below
            first = opts[3]
    except AttributeError:
        return None
    return name, first


load(None, ())                            # error: failing-call; Python returns None
