class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


class Flat:
    def __init__(self, x):
        self.x = x


def slope(coords):
    return coords.x / coords.y


reveal_type(slope)
reveal_type(slope(Point(10, 2)))
slope(Flat(10))
slope(Point(1, 2), 3)
