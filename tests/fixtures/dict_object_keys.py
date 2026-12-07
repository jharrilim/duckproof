# A dict keyed by objects is followed key by key, as one keyed by strings is: peewee keys a row by
# the model's fields. Looked up by one of its keys, an object, a dict finds it, by identity. An
# object whose class defines no `__eq__` is equal to no other key, so one that is not a key is
# not there. One whose class defines `__eq__` may be equal to another key (two points of equal
# coordinates are one key), so what is put under either may be under the other, and a key that
# is not one of the objects may still find one. Before, a dict keyed by objects was followed by
# the join of its keys and values only, so `row.get(field, MISSING)` may have been `MISSING`.
MISSING = object()


class Plain(object):
    pass


class Field(object):
    def __init__(self, name):
        self.name = name

    def __hash__(self):
        return hash(self.name)

    def __eq__(self, other):
        return (self, other)


p = Plain()
q = Plain()
plain = {p: 1}
reveal_type(plain[p])
reveal_type(plain.get(q, MISSING))
plain[q] = "q"
reveal_type(plain[p])
reveal_type(plain[q])
del plain[p]
reveal_type(plain.get(p, MISSING))
reveal_type(plain[q])

title = Field("title")
body = Field("body")
row = {title: "a"}
reveal_type(row[title])
row[body] = 2
reveal_type(row[title])
reveal_type(row[body])
reveal_type(row.get("title", MISSING))
reveal_type(row.get(Field("title"), MISSING))
for column in row:
    reveal_type(row.get(column, MISSING))


# A loop that makes a new key each time round would add one each pass: the dict is followed by
# its join of keys and values only.
def made(names):
    made = {}
    for name in names:
        made[Plain()] = name
    return made


reveal_type(made(input().split()))


# Two keys that may be one: how many keys the dict holds is not known, and a loop over it may not
# run for each.
same = {Field("x"): 1, Field("x"): 2}
reveal_type(len(same))
reveal_type(len(plain))
count = 0
for key in same:
    count += 1
reveal_type(count)
