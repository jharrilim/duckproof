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


# Under classes, a dict is followed key by key too: each name gives its own class. A class that
# is `None` on some runs files what is under it as maybe there.
class FastSqlite(Sqlite):
    pass


if not os.environ.get("FAST"):
    FastSqlite = None
TABLE = {Sqlite: ["sqlite"], FastSqlite: ["fast"], Postgres: ["pg", "postgres"]}
NAMED = dict((alias, cls) for cls, aliases in TABLE.items() for alias in aliases if cls is not None)
reveal_type(NAMED["pg"])
reveal_type(NAMED.get("fast"))
reveal_type(loader("sqlite"))

# `issubclass` is answered from the bases, and the branch it picks knows which classes are left.
picked = NAMED[os.environ.get("NAME") or "sqlite"]
reveal_type(issubclass(FastSqlite or Sqlite, Sqlite))
if issubclass(picked, Sqlite):
    reveal_type(picked)
else:
    reveal_type(picked)
