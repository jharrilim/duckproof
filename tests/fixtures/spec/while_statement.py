# The `while` statement (8.2): the loop ends, and its `else` runs, only when the test comes out
# false, on every path that reaches the test: from before the loop and from the end of each
# iteration, `continue` included. A `break` leaves without the test, and skips the `else`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag

value = None if unknown_flag else "given"
while value is None:
    value = "made"
reveal_type(value)  # expect: Literal["given"] | Literal["made"]

# --- Every path into the test: the end of an iteration, and `continue`.
count = 0
while count < 3:
    count = count + 1
reveal_type(count)  # expect: Literal[3]

word = None if unknown_flag else "given"
while word is None or word == "again":
    if word is None:
        word = "again"
        continue
    word = "done"
reveal_type(word)  # expect: Literal["given"] | Literal["done"]

# --- The test's other forms.
items = [] if unknown_flag else [1]
while not items:
    items = [2]
reveal_type(len(items))  # expect: Literal[1]

# --- `else` runs where the test comes out false; a `break` skips it, and comes past the loop
# without the test.
held = None if unknown_flag else "given"
while held is None:
    if unknown_flag:
        break
    held = "made"
else:
    reveal_type(held)  # expect: Literal["given"] | Literal["made"]
reveal_type(held)  # expect: Literal["given"] | Literal["made"] | None

# --- `while True`: left only through `break`.
state = None
while True:
    state = "set"
    break
reveal_type(state)  # expect: Literal["set"]
