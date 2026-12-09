# A write through an object that stands for several objects made where it was, and only
# those (a list made in each pass through a loop, say), gave up on what every object of its
# kind held, as if it might be any of them. It may only be one of those folded into one that
# stands for several, or one of those that stand for several. The variable written through
# then held an object of its own that might be any of the kind, so the next write through it
# gave up on every one again.
NAMES = ["a", "b"]


class Box:
    def __init__(self):
        self.v = 1


KEEP = Box()


def nest(chars):
    result = []
    for ch in chars:
        if ch == "(":
            result = [result]
        else:
            result.append(ch)
    result.append("end")
    result.append("again")
    return result


def chain(n):
    head = Box()
    for _ in range(n):
        link = Box()
        link.v = head
        head = link
    head.v = "end"
    head.v = "again"
    return head


nest("a(b")
reveal_type(NAMES)  # list[str]
chain(3)
reveal_type(KEEP.v)  # Literal[1]
