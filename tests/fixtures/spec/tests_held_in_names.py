# The `if` statement (8.1) runs a branch only where its test comes out that way. A test whose
# outcome an assignment binds to a name (`ok = x is not None`, `found = bool(match)`) is true
# exactly where the name is, for as long as neither the name nor what the test read is bound
# again: testing the name narrows what the test read as the test itself would. Once one of them
# is bound again, or an object the test looked at may have changed, it no longer does.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.

QUOTES = {'"': '"', "«": "»"}


def close_of(current):
    close = QUOTES.get(current)
    quoted = bool(close)
    if quoted:
        reveal_type(close)  # expect: str
        return close
    return "none"


def by_is(current):
    close = QUOTES.get(current)
    missing = close is None
    if not missing:
        return close.upper()
    return "missing"


def by_kind(value):
    text = isinstance(value, str)
    if text:
        return value.upper()
    return value + 1


def by_both(a, b):
    both = a is not None and b is not None
    if both:
        return a + b
    return 0


def held_as_is(current):
    close = QUOTES.get(current)
    present = close
    if present:
        return close.upper()
    return "absent"


# Bound again after the test: the name no longer says what it holds.
def bound_again(current):
    close = QUOTES.get(current)
    quoted = bool(close)
    close = None if current == '"' else "x"
    if quoted:
        return close
    return "not quoted"


# The object tested may have changed since: it is not taken to be what the test found.
def filled_since():
    items = []
    empty = not items
    items.append(1)
    if empty:
        return items
    return []


reveal_type(close_of('"'))  # expect: Literal['"']
reveal_type(close_of("x"))  # expect: Literal["none"]
reveal_type(by_is("«"))  # expect: str
reveal_type(by_is("x"))  # expect: Literal["missing"]
reveal_type(by_kind("ab"))  # expect: str
reveal_type(by_kind(2))  # expect: Literal[3]
reveal_type(by_both(1, 2))  # expect: Literal[3]
reveal_type(by_both(1, None))  # expect: Literal[0]
reveal_type(held_as_is("«"))  # expect: str
reveal_type(bound_again('"'))  # expect: None
reveal_type(filled_since())  # expect: list[int]
