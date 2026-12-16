# An attribute of an object is found before a method of its class (3.3.2), so what a method is is
# proven only of an object that nothing out of sight has had, or set a name not known on.
class Thing:
    def show(self):
        return 1


def named(name):
    thing = Thing()
    thing.show(1)
    setattr(thing, name, print)
    thing.show(1)


def handed(use):
    thing = Thing()
    use(thing)
    thing.show(1)


# Nor the method itself, kept; and what it gives is not known.
def kept(name):
    thing = Thing()
    setattr(thing, name, print)
    given = thing.show()
    given + "a"
    show = thing.show
    show(1)
