# `import point` in a module of `shapes` imports `shapes.point`, as Python 2 has it.
import point
from point import Point, parse, missing   # error: `shapes.point` does not define `missing`


def draw(points):
    for p in points:
	print p                         # a tab: Python 2 takes it to column 8
    return len(points)


draw([parse("1,2"), Point(3, 4)])
point.fetch("u", async=True)
point.fetch()                           # error: missing `url`
