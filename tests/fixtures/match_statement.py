"""Errors in and after `match` (8.6), each in a function of its own. Every call at the end raises."""
from dataclasses import dataclass

@dataclass
class Move:
    dx: int
    dy: int = 0


class Stop:
    def __init__(self, reason=None):
        self.reason = reason


def need(x):
    return x.name


def in_a_case(v):
    match v:
        case 1:
            return need(1)


def what_the_pattern_took(v):
    match v:
        case ("go", where):
            return where.upper()


def a_field_by_position(v):
    match v:
        case Move(dx, dy):
            return dx + "px"


def an_attribute_found_none(v):
    match v:
        case Stop(reason=None):
            return v.reason.upper()


def the_rest_of_a_mapping(v):
    match v:
        case {"kind": kind, **others}:
            return others["kind"]


def none_matched(v):
    match v:
        case 1:
            found = "one"
        case 2:
            found = "two"
    return found


def one_case_leaves_none(v):
    match v:
        case "a":
            found = None
        case _:
            found = "b"
    return found.upper()


def misspelled_after(v):
    match v:
        case Stop():
            pass
    return v.raeson


def in_a_guard(v):
    match v:
        case str(s) if s.is_digit():
            return s


def too_many_positions(v):
    match v:
        case Move(dx, dy, dz):
            return dz


def no_positions(v):
    match v:
        case Stop(reason):
            return reason


def of_either(v):
    match v:
        case int(n) | [n]:
            return n.upper()


def another_type_by_then(v):
    match v:
        case str() | None:
            return 0
    return v.upper()


def no_such_member(v):
    match v:
        case Stop.NOW:
            return v


in_a_case(1)
what_the_pattern_took(("go", 3))
a_field_by_position(Move(1))
an_attribute_found_none(Stop())
the_rest_of_a_mapping({"kind": 1})
none_matched(3)
one_case_leaves_none("a")
misspelled_after(Stop())
in_a_guard("1")
too_many_positions(Move(1))
no_positions(Stop())
of_either([1])
another_type_by_then(1)
no_such_member(1)
