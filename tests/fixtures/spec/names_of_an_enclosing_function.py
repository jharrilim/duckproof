# 4.2.2: a name bound anywhere in a function is that function's variable, and the functions in it read
# that one, never the module's of the same name nor a builtin, also where it is bound further on.


def take():
    return "module"


def later(items):
    def read():
        return take[0]

    take = items
    return read()


reveal_type(later((1, 2)))  # expect: Literal[1]


def over_a_builtin():
    def read():
        return max

    max = 5
    return read()


reveal_type(over_a_builtin())  # expect: Literal[5]


def in_a_lambda():
    read = lambda: take
    take = "enclosing"
    return read()


reveal_type(in_a_lambda())  # expect: Literal["enclosing"]


def through_two():
    def middle():
        def read():
            return take

        return read()

    take = 15
    return middle()


reveal_type(through_two())  # expect: Literal[15]


def not_bound_there():
    def read():
        return take()

    return read()


reveal_type(not_bound_there())  # expect: Literal["module"]


class Holder:
    # A class body's names are not seen by the functions in it.
    take = 5

    def read(self):
        return take()


reveal_type(Holder().read())  # expect: Literal["module"]
