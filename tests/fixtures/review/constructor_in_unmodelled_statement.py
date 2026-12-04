# A class called inside syntax that is not modelled (try, with, match, an f-string, a slice,
# ...) is assumed to change nothing, but its __init__ / __new__ runs. A chained assignment
# (`x = y = Item()`) is modelled now.
class Box:
    def __init__(self):
        self.v = 1


a = Box()
b = Box()
c = Box()
current = None


class App:
    def __init__(self):
        global current
        current = self
        self.name = "app"
        a.v = "init"


def name_of(app):
    return app.name


try:
    App()
except ValueError:
    pass

reveal_type(a.v)      # duckproof: Literal[1]   python: 'init'
reveal_type(current)  # duckproof: None         python: <App object>
name_of(current)      # duckproof: error duck-constraint (None cannot be passed)   python: fine


class Conn:
    def __init__(self):
        b.v = "opened"

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


with Conn():
    pass
reveal_type(b.v)      # duckproof: Literal[1]   python: 'opened'


class Item:
    def __init__(self):
        c.v = "made"


x = y = Item()
reveal_type(c.v)      # duckproof: Literal["made"]   python: 'made'
