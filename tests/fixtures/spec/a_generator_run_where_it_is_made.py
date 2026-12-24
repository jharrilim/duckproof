# Calling a generator function runs none of its body, which runs as the generator is gone through
# (6.2.9.1). Where that is where it is made, and to the end, what fails in the body fails there; one
# that is left before that does not.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
def sizes(items):
    yield 1
    yield len(items)


def of(items):
    return list(sizes(items))


def handed_on(items):
    yield from sizes(items)


try:
    sizes(None)
    made = "ran"
except TypeError:
    made = "raised"
reveal_type(made)  # expect: Literal["ran"]

try:
    list(sizes(None))
    listed = "ran"
except TypeError:
    listed = "raised"
reveal_type(listed)  # expect: Literal["raised"]

try:
    sum(sizes(None))
    summed = "ran"
except TypeError:
    summed = "raised"
reveal_type(summed)  # expect: Literal["raised"]

try:
    "".join(sizes(None))
    joined = "ran"
except TypeError:
    joined = "raised"
reveal_type(joined)  # expect: Literal["raised"]

try:
    [size for size in sizes(None)]
    comprehended = "ran"
except TypeError:
    comprehended = "raised"
reveal_type(comprehended)  # expect: Literal["raised"]

try:
    print(*sizes(None))
    starred = "ran"
except TypeError:
    starred = "raised"
reveal_type(starred)  # expect: Literal["raised"]

try:
    for size in sizes(None):
        str(size)
    looped = "ran"
except TypeError:
    looped = "raised"
reveal_type(looped)  # expect: Literal["raised"]

try:
    for size in sizes(None):
        break
    left = "ran"
except TypeError:
    left = "raised"
reveal_type(left)  # expect: Literal["ran"]

try:
    one, two = sizes(None)
    unpacked = "ran"
except TypeError:
    unpacked = "raised"
reveal_type(unpacked)  # expect: Literal["raised"]

try:
    list(handed_on(None))
    on = "ran"
except TypeError:
    on = "raised"
reveal_type(on)  # expect: Literal["raised"]

try:
    next(sizes(None))
    begun = "ran"
except TypeError:
    begun = "raised"
reveal_type(begun)  # expect: Literal["ran"]

try:
    of(None)
    through = "ran"
except TypeError:
    through = "raised"
reveal_type(through)  # expect: Literal["raised"]
