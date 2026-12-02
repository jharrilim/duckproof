# A `finally` runs after a handler or an `else` that leaves by `return` or `raise`, and sees
# what they bound.
def parse(s):
    try:
        n = int(s)
    except ValueError:
        status = "bad"
        return None
    finally:
        if s == "x":
            print("status:", status)
    return n


def parse_raising(s):
    try:
        n = int(s)
    except ValueError:
        status = "bad"
        raise
    finally:
        if s == "x":
            print("status:", status)
    return n


def parse_else(s):
    try:
        n = int(s)
    except ValueError:
        return None
    else:
        status = "good"
        return n
    finally:
        if s == "1":
            print("status:", status)


parse("x")
parse_else("1")
try:
    parse_raising("x")
except ValueError:
    pass
