# The methods of `dict`, as the Library Reference defines them (Built-in Types, "Mapping
# Types — dict"): `d[key] = value` sets a key, adding it if it is not there; `d.update(other)`
# does that for each key of `other`. Neither takes a key away: the keys `d` held are still
# there, and each value is one it held or one it was given.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Model(object):
    pass


class Field(object):
    pass


# --- `update` with a dict too large to be followed key by key: the keys are those of both.
numbered = {}
for number in range(70):
    numbered[number] = "n"
labels = {"name": "label"}
labels.update(numbered)
for key in labels:
    reveal_type(key)  # expect: Literal["name"] | int
reveal_type("name" in labels)  # expect: Literal[True]
reveal_type(len(labels))  # expect: int

# --- Keyed by classes, updated with keys of another kind: each key is still one of them.
registry = {Model: "model", Field: "field"}
registry.update(numbered)
for key in registry:
    reveal_type(key)  # expect: type[Model] | type[Field] | int

# --- Assigned key by key past what is followed: the same.
grown = {"name": "label"}
for number in range(70):
    grown[number] = number
for key in grown:
    reveal_type(key)  # expect: Literal["name"] | int

# --- Keys that are each one of more than a few strings: each is still one of them.
many_names = ("n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9")
many = {}
for number in range(70):
    many[many_names[number % 10]] = number
for key in many:
    reveal_type(key)  # expect: Literal["n0"] | Literal["n1"] | Literal["n2"] | Literal["n3"] | Literal["n4"] | Literal["n5"] | Literal["n6"] | Literal["n7"] | Literal["n8"] | Literal["n9"]
reveal_type("n10" in many)  # expect: Literal[False]
