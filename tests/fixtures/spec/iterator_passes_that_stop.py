# Some ways of going through an iterator stop at an item that decides them (Library Reference,
# "Iterator Types", `any`, `all`; membership tests 6.10.2): `x in it` at the first item equal to
# `x`, `any` at the first true one, `all` at the first false one. Where none decides, they go
# through it to the end, and what goes through it after gets nothing; where one does, what
# follows gets the items after it.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def accepts(header):
    types = (part.strip() for part in header.split(","))
    has_json = any(kind == "json" for kind in types)
    has_sse = any(kind == "sse" for kind in types)
    return has_json, has_sse


def looked_for(names):
    keys = (name.lower() for name in names)
    has_length = "length" in keys
    has_type = "type" in keys
    return has_length, has_type


def rest_after(lines):
    it = iter(lines)
    if "start" in it:
        return list(it)
    return list(it)


def rest_after_any(values):
    it = iter(values)
    if any(it):
        return list(it)
    return list(it)


def all_then_rest(values):
    it = iter(values)
    if not all(it):
        return list(it)
    return list(it)


reveal_type(accepts("json, sse"))  # expect: tuple[bool, bool]
reveal_type(accepts("sse, json"))  # expect: tuple[bool, bool]
reveal_type(looked_for(["Type", "Length"]))  # expect: tuple[bool, bool]
reveal_type(rest_after(["a", "start", "b"]))  # expect: list[str]
reveal_type(rest_after(["a", "b"]))  # expect: list[str]
reveal_type(rest_after_any([0, 1, 2]))  # expect: list[int]
reveal_type(all_then_rest([1, 0, 2]))  # expect: list[int]
