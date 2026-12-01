# Generator functions: what calling one gives, and what its body requires of the arguments.
class Point:
    def __init__(self, x):
        self.x = x


def numbers():
    yield 1
    yield 2


reveal_type(numbers)
reveal_type(numbers())
for number in numbers():
    reveal_type(number)
reveal_type(list(numbers()))


def names(items):
    for item in items:
        yield item.name


reveal_type(names)
names([None])                         # warning: fails when it is gone through, which it is not here
try:
    list(names([Point(1)]))           # a `Point` has no `name`, but the handler catches it
except AttributeError:
    pass
names()                               # error: the call itself fails


def points(count):
    for index in range(count):
        yield Point(index)


for point in points(3):
    reveal_type(point)                # Unknown: the generator holds it, and may change it
    reveal_type(point.x)


def both(first, second):
    yield from first
    yield from second
    yield None


reveal_type(both([1], ["a"]))
for value in both([1], ["a"]):
    reveal_type(value)


# The body does not run where the generator is made.
log = []


def record(entry):
    log.append(entry)
    yield entry


pending = record(1)
reveal_type(log)


def countdown(start):
    while start:
        yield start
        start = start - 1
    return "done"


reveal_type(countdown(3))


def pairs(mapping):
    for key in mapping:
        yield key, mapping[key]


for key, held in pairs({"a": 1}):
    reveal_type(key)
    reveal_type(held)
