# A loop's `else` runs when the loop ends without `break`: after the last element, when there
# is none, or when the `while` test is false. Before, a loop with an `else` was not modelled.


# Found by `break`, or the `else` raises: either way `found` is assigned past the loop.
def find(items, wanted):
    for item in items:
        if item == wanted:
            found = item
            break
    else:
        raise KeyError(wanted)
    return found


reveal_type(find(["a", "b"], "b"))  # str


def first_even(numbers):
    for n in numbers:
        if n % 2 == 0:
            result = n
            break
    else:
        result = None
    return result


reveal_type(first_even([1, 3]))  # None | int


# The `else` does not run on the way out through `break`.
def last_word(words):
    for word in words:
        if not word:
            break
    else:
        tail = "done"
    return tail  # warning: may be unbound


last_word(["x"])

# Nothing to go through: the `else` runs.
for x in []:
    pass
else:
    empty = "empty"
reveal_type(empty)  # Literal["empty"]

# A `while` with no `break`: the `else` always runs once the test is false.
i = 0
while i < 3:
    i += 1
else:
    finished = True
reveal_type(finished)  # Literal[True]

while 0:
    pass
else:
    never_looped = "yes"
reveal_type(never_looped)  # Literal["yes"]

# A `break` in the inner loop's `else` leaves the outer loop.
for row in [[1, 2], [3]]:
    for cell in row:
        if cell == 3:
            break
    else:
        continue
    break

# `while True` is left only through `break`: its `else` never runs.
while True:
    status = "stopped"
    break
else:
    status = None
reveal_type(status)  # Literal["stopped"]

find(None, 1)  # error: `None` is not iterable
