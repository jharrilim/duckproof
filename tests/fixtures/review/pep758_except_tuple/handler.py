def parse(x):
    if x is None:
        raise TypeError("x is None")
    try:
        return int(x)
    except ValueError, TypeError:
        return None


print(parse("3"))
print(parse([1]))
