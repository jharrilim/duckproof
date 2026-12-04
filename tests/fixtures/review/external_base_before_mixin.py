# With an external base first in the bases, its __init__ is the one Python calls;
# the checker uses the project mixin's __init__ found later in the order.
import threading


class Mixin:
    def __init__(self):
        self.mixed = True


class Table(dict, Mixin):
    pass


class Worker(threading.Thread, Mixin):
    pass


reveal_type(Table({"a": 1}))   # duckproof: error type::arity   python: {'a': 1}
Worker(None, print)            # duckproof: error type::arity   python: fine
