# Subscriptions (6.3.2): a list indexed by an integer gives the item at that position, a negative
# index counting from the end; an index outside the list raises `IndexError`. Where the list's
# items are known one by one, so is its length.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def item(items, index):
    try:
        return items[index]
    except IndexError:
        return "past the end"


def grow(items):
    items.append("c")
    return items


pair = ["a", "b"]
reveal_type(item(pair, 1))  # expect: Literal["b"]
reveal_type(item(pair, -2))  # expect: Literal["a"]
reveal_type(item(pair, 2))  # expect: Literal["past the end"]
reveal_type(item(pair, -3))  # expect: Literal["past the end"]
reveal_type(item([], 0))  # expect: Literal["past the end"]
reveal_type(item(grow(["a", "b"]), 2))  # expect: Literal["c"]
