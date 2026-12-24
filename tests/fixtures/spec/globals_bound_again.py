# A function looks a global name up when it runs, not where it is defined (4.2.2, "Resolution of names"): it
# finds what the name was bound to last by then. Where everything that binds it came before the `def`, that is
# what it holds there.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.


# --- Bound again before the function is defined.
def step():
    return "first"


first_step = step


def step():
    return "second"


def after():
    reveal_type(step())  # expect: Literal["second"]
    reveal_type(first_step())  # expect: Literal["first"]


after()


# --- One that calls the one it took the name of.
def wrapped(n):
    return n + 1


if len("ab") == 2:
    inner = wrapped

    def wrapped(n):
        return inner(n) * 10


def uses_wrapped():
    reveal_type(wrapped(1))  # expect: Literal[20]


uses_wrapped()

# --- Bound again after it.
size = 1


def current():
    return size


size = "large"
reveal_type(current())  # expect: Literal["large"]

# --- And by a function.
count = 0
count = 1


def grow():
    global count
    count = "many"


def read():
    return count


reveal_type(read())  # expect: Literal[1]
grow()
reveal_type(read())  # expect: Literal["many"]
