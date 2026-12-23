# `type(obj)` with one argument gives the class of `obj` (Library Reference, `type`), and two
# classes compare as `type` compares them, by identity (6.10.1, 6.10.3), unless a metaclass
# defines a comparison of its own. So `type(x) == C` and `type(x) is C` are decided wherever the
# class of `x` is known: true for its class itself, false for any other, a subclass or base
# included.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag


class Box:
    pass


class Crate(Box):
    pass


reveal_type(type(None) == list)  # expect: Literal[False]
reveal_type(type(None) is list)  # expect: Literal[False]
reveal_type(type(None) == type(None))  # expect: Literal[True]
reveal_type(type([1]) == list)  # expect: Literal[True]
reveal_type(type([1]) is list)  # expect: Literal[True]
reveal_type(type([1]) != list)  # expect: Literal[False]
reveal_type(type([1]) == tuple)  # expect: Literal[False]
reveal_type(type((1,)) == tuple)  # expect: Literal[True]
reveal_type(type({}) == dict)  # expect: Literal[True]
reveal_type(type({1}) == set)  # expect: Literal[True]
reveal_type(type("a") == str)  # expect: Literal[True]
reveal_type(type("a") == bytes)  # expect: Literal[False]
reveal_type(type(1) == int)  # expect: Literal[True]
reveal_type(type(1.5) == int)  # expect: Literal[False]
# `bool` is a subclass of `int`, and not `int` itself.
reveal_type(type(True) == int)  # expect: Literal[False]
reveal_type(type(True) is bool)  # expect: Literal[True]
reveal_type(int == bool)  # expect: Literal[False]
reveal_type(list is dict)  # expect: Literal[False]

reveal_type(type(Box()) == Box)  # expect: Literal[True]
reveal_type(type(Crate()) == Box)  # expect: Literal[False]
reveal_type(type(Box()) == list)  # expect: Literal[False]


# A test decided so decides the branch: going through each item of a dict, the body under the
# test runs for the list alone.
def options_only():
    to_check = {"nsfw": None, "options": ["type", "name"]}
    seen = []
    for key, value in to_check.items():
        if type(to_check[key]) == list:
            for option in value:
                seen.append(option)
    return seen


reveal_type(options_only())  # expect: list[Literal["type"] | Literal["name"]]

# What is not known may be of any class.
held = [1] if unknown_flag else None
reveal_type(type(held) == list)  # expect: bool
