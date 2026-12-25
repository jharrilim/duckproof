# Code run with `exec` in the module's own namespace is handed everything the module holds, as
# any code that is not followed is handed what it is given: it may change a class, and put
# another method in place of one. A call the method as written does not take is then a
# warning, not an error. (Python runs this, and prints 1.)
class Counter(object):
    def bump(self, by):
        return by

    def twice(self):
        return self.bump(1, 2)  # warning: `bump` may have been replaced


def run(code):
    exec(code, globals(), {})


run("Counter." + "bump = lambda self, a, b: a")
print(Counter().twice())
