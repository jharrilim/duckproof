# A loop that makes an object each time round, written on the next pass through what stands
# for it, settles. Each pass made a new list, which a join folded into the one that stands for
# them all; the next pass wrote through that one, and so to the list made the pass before,
# which held less. Every pass left the list it made last changed, so no two passes ended
# alike, and once out of passes the loop took nothing the program held as known. Found in
# django's `regex_helper.normalize`. So did one that joined two objects it made into one that
# stands for both, made anew each pass (django's `FilterExpression.resolve`), and one that
# called a function whose loop made an object on its way out by `return` (django's
# `autoreload.code_changed`).
import json
import sys

LIMIT = 10
NAMES = ["a", "b"]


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


class Marked:
    def __init__(self, text):
        self.text = text


def apply(value, filters):
    for func in filters:
        result = func(value)
        if result:
            value = Marked(result)
        else:
            value = Marked(func)
    return NAMES


_seen = {}


def changed(names):
    global _seen
    for name in names:
        if name not in _seen:
            _seen[name] = 1
            continue
        _seen = {}
        return True
    return False


def watch(names):
    while len(names) > 1:
        if changed(names):
            names = names[1:]
    return LIMIT


reveal_type(apply("a", json.loads("[]")))  # list[str]
reveal_type(watch(sys.argv[1:]))  # Literal[10]
reveal_type(NAMES)  # list[str]
reveal_type(nest("a(b"))  # Literal[10]
reveal_type(regroup("a(b)c"))  # Literal[10]
reveal_type(chain(3).v)  # Box
reveal_type(LIMIT)  # Literal[10]
