# An f-string whose values are strings, numbers, `bool`s or `None` known as it runs, each put in
# as it is (no `!r`, no format spec), is the text it makes; implicitly joined strings too. Any
# other is a `str`. `getattr` takes an attribute name written as such an f-string, of names
# that hold known values, as it takes one written out. Before, every f-string was a `str`.
import os


class Repo(object):
    def get_users(self):
        return ["u"]


name = "users"
count = 3
reveal_type(f"get_{name}")
reveal_type(f"{count} items, {True}, {None}" "!")
reveal_type(f"{count!r}")
reveal_type(f"{count:>4}")
reveal_type(f"{os.environ.get('X')}")
reveal_type(getattr(Repo(), f"get_{name}")())
getattr(Repo(), f"get_{name}x")()
