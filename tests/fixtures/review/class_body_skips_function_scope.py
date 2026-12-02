# A class body in a function looks up a name it also assigns in the class, then the module:
# never in the function.
x = "mod"


def f():
    x = "fn"

    class K:
        y = x
        x = "cls"

    return K


name = "module"


def make():
    name = None

    class K:
        label = name.upper()
        name = "k"

    return K


reveal_type(f().y)
reveal_type(make().label)
