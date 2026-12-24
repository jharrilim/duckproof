# What a builtin function refuses of the values it is given.
def port_of(address):
    host, port = address.split(":")
    return int(port)


port_of("localhost:80")
port_of("localhost:http")


def halves(count):
    return [0 for _ in range(count / 2)]


halves(4)


def joined():
    return sum(["a", "b"])


def pairs():
    return dict([("a", 1, 2)])


def by_none_at_all(step=0):
    return range(0, 10, step)


by_none_at_all()


def percent():
    return "%d%" % 50


def wrong_code():
    return "{:.2f}".format("1.5")


def opened(path):
    return open(path, mode="wr")


# Caught, by what catches it.
def caught(text="x"):
    try:
        return int("x")
    except ValueError:
        return None


def not_caught():
    try:
        return int("x")
    except TypeError:
        return None


# Resting on what is not known, nothing.
def unknown(text, count):
    return int(text), range(count), chr(count), text.split(count)
