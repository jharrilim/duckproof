# A class picked by name from a table of them, as a backend is: one of those the table holds,
# followed as each.
import os
import threading


class Sqlite(object):
    def __init__(self, name, **options):
        self.name = name

    def connect(self):
        return 1


class Postgres(object):
    def __init__(self, name, **options):
        self.name = name

    def connect(self):
        return 2


ALIASES = {Sqlite: ["sqlite", "sqlite3"], Postgres: ["postgres"], None: ["none"]}

# `dict` of pairs: what the pairs hold. The `None` the condition leaves out is not among them.
ENGINES = dict((alias, cls) for cls, aliases in ALIASES.items() for alias in aliases
               if cls is not None)
reveal_type(ENGINES)


def loader(engine, **options):
    return ENGINES[engine.lower()]("db", **options)


# What the environment holds is not known: any of them.
backend = loader(os.environ.get("BACKEND") or "sqlite")
reveal_type(backend)
reveal_type(backend.connect())
backend.disconnect()  # error: none of them has `disconnect`

# Picked by a test that is not known, each is called as it is.
chosen = Sqlite if os.environ.get("SQLITE") else Postgres
reveal_type(chosen("x"))

# A comprehension over what is known item by item gives its items.
pairs = [(part, part.upper()) for part in ("host", "port")]
reveal_type(pairs[1][1])
settings = {key: len(key) for key in ("host", "user")}
reveal_type(settings.get("password", 0))


# An object of a thread's own is an object like any other.
class State(threading.local):
    def __init__(self):
        super(State, self).__init__()
        self.closed = True


reveal_type(State().closed)
