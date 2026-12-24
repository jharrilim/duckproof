# A variable holds the same object until it is bound again (4.2.1), so asking it again whether it is
# `None` (6.10.3) finds what the first test found: of the ways through two `if`s, only those that
# agree are ever taken. What a branch of the first left is there in the branches that go with it.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import json


def given(text):
    return json.loads(text)


def named(value):
    if value is None:
        name = "none"
    else:
        name = 3
    if value is None:
        return name.upper()
    return name + 1


reveal_type(named(given("null")))  # expect: Literal["NONE"] | Literal[4]
reveal_type(named(given("1")))  # expect: Literal["NONE"] | Literal[4]


# --- Asked with something else, and with a constant bound between.
def popped(key, force):
    row = {"name": "x", "id": 3}
    if row and key is None:
        row.pop("id")
    count = 1
    if key is not None and not force:
        return "update", len(row) + count
    elif row:
        return "insert", len(row) + count


reveal_type(popped(given("null"), False)[1])  # expect: Literal[2] | Literal[3]
reveal_type(popped(given("1"), False))  # expect: tuple[Literal["insert"], Literal[2]] | tuple[Literal["update"], Literal[3]]


# --- Within a branch it decides.
def nested(value):
    if value is not None:
        if value is None:
            return "never"
        return "some"
    return "none"


reveal_type(nested(given("1")))  # expect: Literal["some"] | Literal["none"]


# --- Bound again, it may be anything.
def rebound(value):
    if value is not None:
        value = given("null")
        if value is None:
            return "none now"
    return "other"


reveal_type(rebound(given("1")))  # expect: Literal["none now"] | Literal["other"]


def in_a_loop(value):
    if value is None:
        return "none"
    for _ in range(2):
        if value is None:
            return "none later"
        value = given("null")
    return "never"


reveal_type(in_a_loop(given("1")))  # expect: Literal["none"] | Literal["none later"] | Literal["never"]


def by_another(value):
    def put(new):
        nonlocal value
        value = new

    if value is None:
        return "none"
    put(given("null"))
    if value is None:
        return "none later"
    return "never"


reveal_type(by_another(given("1")))  # expect: Literal["none"] | Literal["none later"] | Literal["never"]


# --- A key taken out leaves what the others hold.
row = {"name": "x", "id": 3}
reveal_type(row.pop("id"))  # expect: Literal[3]
reveal_type(row)  # expect: dict[Literal["name"], Literal["x"]]
row = {"name": "x", "id": 3}
del row["id"]
reveal_type([value for value in row.values()])  # expect: list[Literal["x"]]
