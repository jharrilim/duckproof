g = 1


def setg():
    global g
    g = "s"


def noop():
    pass


for fn in [noop, setg]:
    fn()
reveal_type(g)
if g == 1:
    reveal_type("wrong branch")

g = 1
table = {"k": setg}
table.get("k")()
reveal_type(g)


class Box:
    def __init__(self):
        self.v = 1

    def setv(self):
        self.v = "s"


b = Box()
{"m": b.setv}.get("m")()
reveal_type(b.v)
