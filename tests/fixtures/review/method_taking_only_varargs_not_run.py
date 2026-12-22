# A method whose parameters are only `*args` (so `self` is `args[0]`) was treated as "a method
# without a self parameter": a call on an instance was taken to fail before the body runs, and
# what the body does was never seen. It is given the object as the first item of `*args` and
# followed (3.2, "Instance methods").
import sys

_log = None


class Tracer:
    def start(*args, **kwargs):
        global _log
        self = args[0]
        self.started = True
        _log = sys

    started = None


t = Tracer()
t.start()
reveal_type(_log)                     # was: `None`.  Python: module
reveal_type(t.started)                # was: `None`.  Python: bool True


def flush():
    return _log.argv


flush()                               # was: error[type::failing-call] this call fails: `None` has no attribute `argv`.  Python: fine


def hook(*args):                      # the same through a function stored on a class
    global _log2
    _log2 = sys


_log2 = None


class Plugin:
    run = hook


Plugin().run()
_log2.argv                            # was: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine
