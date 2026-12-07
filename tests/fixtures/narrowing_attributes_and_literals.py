# A test of an attribute narrows what the object holds under it on each path, as a test of a
# variable does: `is None`, `is not None`, `==`, truthiness and `isinstance`. Only for an
# attribute the object certainly holds itself, read without running anything (no property,
# descriptor or `__getattribute__`), of an object known for certain. A test of a variable or
# attribute against literals with `==`, `!=`, `in` and `not in` keeps the literals it may be
# that pass. Before, an attribute kept every possibility past its test, and `==` and `in`
# narrowed nothing.
import os


class Conn(object):
    def close(self):
        return 1


class Holder(object):
    def __init__(self):
        self.conn = None
        self.mode = "r" if os.environ.get("MODE") else "w"
        if os.environ.get("CONN"):
            self.conn = Conn()

    def open(self):
        if self.conn is None:
            self.conn = Conn()
        return self.conn


holder = Holder()
reveal_type(holder.conn)
if holder.conn is not None:
    reveal_type(holder.conn)
else:
    reveal_type(holder.conn)
if holder.conn:
    reveal_type(holder.conn)
if isinstance(holder.conn, Conn):
    reveal_type(holder.conn)
else:
    reveal_type(holder.conn)
reveal_type(holder.open())
reveal_type(holder.conn)

mode = holder.mode
if mode == "r":
    reveal_type(mode)
else:
    reveal_type(mode)
if "w" != mode:
    reveal_type(mode)
if mode in ("r", "a"):
    reveal_type(mode)
if mode not in ["r"]:
    reveal_type(mode)
# `is` asks after identity, which equal values need not share.
if mode is "r":
    reveal_type(mode)
# A misspelt method lacking from each string it may be.
mode.upperx()


# A property may give something else at each read: not narrowed.
class Computed(object):
    @property
    def conn(self):
        return Conn() if os.environ.get("CONN") else None


computed = Computed()
if computed.conn is not None:
    reveal_type(computed.conn)
