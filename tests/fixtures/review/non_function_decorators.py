class Registry:
    def __init__(self):
        self.fns = []
        self.n = 0

    def add(self, f):
        self.fns.append(f)
        self.n = "changed"
        return f

    def __call__(self, f):
        self.n = "called"
        return f


r = Registry()


@r.add
def first():
    return 1


reveal_type(r.fns)
reveal_type(r.n)
for f in r.fns:
    reveal_type(f)

r2 = Registry()


@r2
def second():
    pass


reveal_type(r2.n)

seen = 0


class Wrap:
    def __init__(self, f):
        global seen
        seen = "wrapped"


@Wrap
def third():
    pass


reveal_type(seen)

table = []


@table.append
def fourth():
    pass


reveal_type(table)
