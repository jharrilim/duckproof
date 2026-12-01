class Flat:
    def __init__(self, x):
        self.x = x
from unseen import items, lock, compute, unknown_pair, decorator  # code the checker cannot see

class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


def slope(coords):
    return coords.x / coords.y


# Augmented assignment is `count = count + 1`, and the loop widens it.
count = 0
for item in items:
    count += 1
reveal_type(count)

# A statement that is not modelled still runs: what it rebinds is no longer known.
shape = Flat(1)
with lock:
    shape = Point(1, 2)
reveal_type(shape)
slope(shape)

total = 0
try:
    total = compute()
except ValueError as error:
    pass
reveal_type(total)

# So does one that assigns an attribute.
flat = Flat(1)
with lock:
    flat.y = 2
slope(flat)

# Tuple unpacking.
a, b = 1, "x"
reveal_type(a)
reveal_type(b)
first, second = unknown_pair()
reveal_type(first)


# A decorator may replace the function with anything, so calls to it are not checked.
@decorator
def wrapped(coords):
    return coords.x


wrapped(1, 2, 3)
