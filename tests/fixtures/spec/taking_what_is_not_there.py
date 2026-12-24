# Taking an item out of a collection, or asking where one is, raises where it is not there (Library
# Reference, "Mutable Sequence Types", "Common Sequence Operations", "Set Types", "Mapping Types"):
# `IndexError` for an index past the end, `ValueError` for a value a sequence does not hold,
# `KeyError` for a key or a member. `max` and `min` of nothing raise `ValueError`. Nothing is changed.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.


def index_error(work):
    try:
        work()
    except IndexError:
        return "caught"
    return "went on"


def key_error(work):
    try:
        work()
    except KeyError:
        return "caught"
    return "went on"


def value_error(work):
    try:
        work()
    except ValueError:
        return "caught"
    return "went on"


# --- Lists.
def pops_nothing():
    [].pop()


def pops_past_the_end():
    [1].pop(3)


def removes_none_equal():
    [1, 2].remove(5)


def deletes_past_the_end():
    row = [1]
    del row[1]


def puts_past_the_end():
    row = [1]
    row[-2] = 0


reveal_type(index_error(pops_nothing))  # expect: Literal["caught"]
reveal_type(index_error(pops_past_the_end))  # expect: Literal["caught"]
reveal_type(value_error(removes_none_equal))  # expect: Literal["caught"]
reveal_type(index_error(deletes_past_the_end))  # expect: Literal["caught"]
reveal_type(index_error(puts_past_the_end))  # expect: Literal["caught"]


# --- Where a value is.
def finds_none_in_a_list():
    ["a"].index("b")


def finds_none_in_a_tuple():
    (1, 2).index(3)


def finds_none_in_a_string():
    "abc".index("z")


reveal_type(value_error(finds_none_in_a_list))  # expect: Literal["caught"]
reveal_type(value_error(finds_none_in_a_tuple))  # expect: Literal["caught"]
reveal_type(value_error(finds_none_in_a_string))  # expect: Literal["caught"]
reveal_type(["a", "b"].index("b"))  # expect: Literal[1]
reveal_type("abcb".index("b"))  # expect: Literal[1]
reveal_type("abcb".rindex("b"))  # expect: Literal[3]


# --- Sets and dicts.
def removes_no_member():
    {"a"}.remove("b")


def pops_no_member():
    set().pop()


def pops_no_key():
    {"a": 1}.pop("b")


def pops_no_item():
    {}.popitem()


def deletes_no_key():
    held = {"a": 1}
    del held["b"]


reveal_type(key_error(removes_no_member))  # expect: Literal["caught"]
reveal_type(key_error(pops_no_member))  # expect: Literal["caught"]
reveal_type(key_error(pops_no_key))  # expect: Literal["caught"]
reveal_type(key_error(pops_no_item))  # expect: Literal["caught"]
reveal_type(key_error(deletes_no_key))  # expect: Literal["caught"]


# --- `max` and `min`.
def largest_of_nothing():
    max([])


def smallest_of_nothing():
    min((), key=len)


reveal_type(value_error(largest_of_nothing))  # expect: Literal["caught"]
reveal_type(value_error(smallest_of_nothing))  # expect: Literal["caught"]
reveal_type(max([], default=0))  # expect: Literal[0]

# --- Nothing is changed.
kept = [1, 2]
try:
    kept.remove(3)
except ValueError:
    reveal_type(len(kept))  # expect: Literal[2]

# --- What is there is taken.
row = [1.0, 2, 3]
row.remove(1)
reveal_type(row.pop(-1))  # expect: Literal[3]
reveal_type(len(row))  # expect: Literal[1]
letters = {"a", "b"}
letters.discard("c")
letters.remove("a")
reveal_type(len(letters))  # expect: Literal[1]
reveal_type({"a": 1}.pop("b", None))  # expect: None
