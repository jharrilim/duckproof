# `None` on either side of an arithmetic operator, with a builtin value on the other: Python
# raises `TypeError` (data model 3.3.8).
import os

TIMEOUT = None


def milliseconds():
    return TIMEOUT * 1000  # error


def total(values):
    count = None
    return len(values) / count  # error


def label():
    return "%s seconds" % TIMEOUT  # fine: formats `None`


def optional(kind):
    return kind | None  # fine: `kind` may be a class


def maybe():
    limit = None if os.environ.get("X") else 5
    return limit + 1  # fine here: only possibly `None`
