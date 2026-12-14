# Iterators, as the Python Library Reference defines them ("Iterator Types", and `iter`,
# `reversed`, `enumerate`, `zip`, `filter`, `itertools.chain`): an iterator made from a list,
# set or dict holds the object, not a copy of what it holds, and reads it only as it is gone
# through. What was added to it, or put in its places, after the iterator was made, the
# iterator gives too. Making one changes nothing, and goes through nothing yet.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from itertools import chain

# --- Added after the iterator was made, before it is gone through.
items = [1]
iterated = iter(items)
zipped = zip(items)
enumerated = enumerate(items)
chained = chain(items, (2,))
filtered = filter(None, items)
items.append("late")
reveal_type(list(iterated))  # expect: list[Literal[1] | Literal["late"]]
reveal_type(list(zipped))  # expect: list[tuple[Literal[1] | Literal["late"]]]
reveal_type([item for _, item in enumerated])  # expect: list[Literal[1] | Literal["late"]]
reveal_type(list(chained))  # expect: list[Literal[1] | Literal["late"] | Literal[2]]
reveal_type(list(filtered))  # expect: list[Literal[1] | Literal["late"]]

# --- Put in its place: `reversed` reads a list's items as it reaches them.
values = [1]
backwards = reversed(values)
values[0] = "set"
reveal_type(list(backwards))  # expect: list[Literal["set"]]

# --- Added while it is gone through, in the body of the loop over it.
todo = [1]
seen = []
for index, item in enumerate(todo):
    seen.append(item)
    if item == 1:
        todo.append("late")
reveal_type(seen)  # expect: list[Literal[1] | Literal["late"]]

queue = {"first": 1}
keys = []
for key in iter(list(queue)):
    keys.append(key)
reveal_type(keys)  # expect: list[Literal["first"]]

# --- What nothing changes is read where the iterator is made.
reveal_type(list(zip((1, 2), ("a", "b"))))  # expect: list[tuple[Literal[1] | Literal[2], Literal["a"] | Literal["b"]]]
reveal_type(list(chain()))  # expect: list[Never]
reveal_type(next(iter({"only": 1})))  # expect: Literal["only"]
reveal_type(list(chain((1,), range(2))))  # expect: list[Literal[1] | Literal[0]]


# --- Going through what objects hold changes none of it: django's model options, whose fields
# are gone through in turn, keep them.
class Field(object):
    def __init__(self, name):
        self.name = name


class Options(object):
    def __init__(self):
        self.local_fields = [Field("id")]
        self.local_many_to_many = [Field("tags")]
        self.private_fields = []


options = Options()
names = {field.name for field in chain(options.local_fields, options.local_many_to_many, options.private_fields)}
reveal_type(names)  # expect: set[Literal["id"] | Literal["tags"]]
reveal_type(options.local_fields[0].name)  # expect: Literal["id"]
reveal_type(len(options.private_fields))  # expect: Literal[0]
