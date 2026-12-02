# `a = b = v` evaluates `v` once and assigns it to each target, left to right. Before, it was
# not modelled: the names were `Unknown`, and so was every object it read.


a = b = [1]
a.append(2)
reveal_type(b)  # list[int]


class Point(object):
    def __init__(self):
        self.x = self.y = 0


p = Point()
reveal_type(p.y)  # Literal[0]

first, (second, third) = pair = (1, ("a", None))
reveal_type(second)  # Literal["a"]
reveal_type(pair)  # tuple[Literal[1], tuple[Literal["a"], None]]

# A target that is not modelled (a slice) leaves the statement unmodelled, as before.
items = [0, 1]
items[:1] = head = [5]
reveal_type(head)  # Unknown



def size(items):
    return len(items)


total = count = None
size(count)  # error: `None` has no length
