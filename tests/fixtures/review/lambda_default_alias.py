# The default of a lambda parameter is another name for the object, as a def's default is,
# but the object is not forgotten for it.
class Box:
    def __init__(self):
        self.v = 1


b = Box()
get = lambda o=b: o
get().v = "s"
reveal_type(b.v)      # 's': a default is kept as the object now

c = Box()
poke = lambda o=c: setattr(o, "v", "s")
poke()
reveal_type(c.v)      # 's': a default is kept as the object now
