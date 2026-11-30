# Type annotations: taken on trust, and labelled as such.
from typing import Callable, Dict, List, Literal, Optional, Union


class Point:
    def __init__(self, x: int, y: int) -> None:
        self.x = x
        self.y = y

    def moved(self, by: "Point") -> "Point":
        return Point(self.x + by.x, self.y + by.y)


class Other:
    pass


# An argument that does not fit what the parameter is declared to be.
def double(n: int) -> int:
    return n * 2


reveal_type(double)
reveal_type(double(2))
double("ab")
double(None)
double(2.5)
double(True)


def greet(name: str, times: int = 1) -> str:
    return name * times


greet("a")
greet(1)
greet("a", "b")


def shift(point: Point, by: Optional[Point] = None) -> Point:
    if by is None:
        return point
    return point.moved(by)


origin = Point(0, 0)
reveal_type(shift(origin).x)
shift(origin, None)
shift(Other())
shift(origin, Other())
shift(5)


def total(values: List[int]) -> int:
    result = 0
    for value in values:
        result += value
    return result


total([1, 2])
total([])
total(["a"])
total((1, 2))
total(5)


def lookup(table: Dict[str, int], key: str) -> Union[int, None]:
    return table.get(key)


lookup({"a": 1}, "a")
lookup({1: "a"}, "a")
lookup([], "a")


def apply(function: Callable[[int], int], value: int) -> int:
    return function(value)


apply(double, 1)
apply(5, 1)


def mode(kind: Literal["r", "w"]) -> None:
    pass


mode("r")
mode("x")


def either(value: int | str) -> None:
    pass


either(1)
either("a")
either(None)


# A body that does not return what the function is declared to.
def wrong() -> int:
    return "s"


def right() -> Optional[int]:
    return None


# A variable that is assigned something other than it is declared to be: the value is what
# it is.
count: int = "many"
reveal_type(count)
limit: int = 3


# A call that is not followed gives what the function is declared to return.
def countdown(n: int) -> int:
    if n <= 0:
        return 0
    return countdown(n - 1)


reveal_type(countdown(100))


# What is worked out from a declared type is a warning, not an error: it holds only if the
# annotation does.
depth = countdown(100)
reveal_type(depth + 1)
depth + "s"
depth.missing
1 + "s"

# Nothing is said about what is not understood.
def loose(a: "Whatever", b: object, c) -> "Unresolved":
    return a


loose(1, 2, 3)


# A call that never returns is still declared to give something.
def numbers(limit: int) -> List[int]:
    return numbers(limit)


reveal_type(numbers(3))
