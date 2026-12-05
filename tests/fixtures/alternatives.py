# One call of what may be any of several classes makes one object: the others are never made.
# A method they share runs once for whichever it is, and what it writes is written to it.
import os


class Base(object):
    def __init__(self, name):
        self.params = {}
        self.init(name)

    def init(self, name):
        self.name = name
        self.conn = None

    def connect(self):
        self.conn = self.open()
        return self.conn

    def close(self):
        self.conn = None


class Lite(Base):
    def open(self):
        return 1


class Server(Base):
    def init(self, name, port=5432):
        self.port = port
        super(Server, self).init(name)

    def open(self):
        return "socket"


class Replica(Server):
    pass


picked = Lite if os.environ.get("LITE") else Server if os.environ.get("SERVER") else Replica
db = picked("x")
reveal_type(db)
reveal_type(db.name)
reveal_type(db.connect())
reveal_type(db.conn)
db.close()
reveal_type(db.conn)
db.name = "y"
reveal_type(db.name)
# Deleted from whichever it is.
del db.params
reveal_type(db.params)  # error: none of them has `params` any more
db.missing()  # error: none of them has `missing`

# Two objects that both exist: a write through either only may reach each of them.
first, second = Lite("a"), Server("b")
either = first if os.environ.get("FIRST") else second
either.name = "c"
reveal_type(first.name)
