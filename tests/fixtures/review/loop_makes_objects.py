# A loop that makes an object each time round, written on the next pass through what stands
# for it, settles. Each pass made a new list, which a join folded into the one that stands for
# them all; the next pass wrote through that one, and so to the list made the pass before,
# which held less. Every pass left the list it made last changed, so no two passes ended
# alike, and once out of passes the loop took nothing the program held as known. Found in
# django's `regex_helper.normalize`.
LIMIT = 10


def nest(chars):
    result = []
    for ch in chars:
        if ch == "(":
            result = [result]
        else:
            result.append(ch)
    return LIMIT


class Group(list):
    pass


def regroup(chars):
    result = []
    starts = []
    for ch in chars:
        if ch == "(":
            starts.append(len(result))
        elif ch == ")":
            start = starts.pop()
            inner = Group(result[start:])
            result = result[:start] + [inner]
        else:
            result.append(ch)
    return LIMIT


class Box:
    def __init__(self, v=1):
        self.v = v


def chain(n):
    head = Box()
    for _ in range(n):
        link = Box()
        link.v = head
        head = link
    return head


reveal_type(nest("a(b"))  # Literal[10]
reveal_type(regroup("a(b)c"))  # Literal[10]
reveal_type(chain(3).v)  # Box
reveal_type(LIMIT)  # Literal[10]
