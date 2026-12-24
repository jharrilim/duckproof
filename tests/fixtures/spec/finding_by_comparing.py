# Finding an item by comparing it with those held (Library Reference, "Common Sequence Operations" and
# `bisect`): `index` and `remove` take the first item that is the one asked for, or equals it; `bisect`
# compares by `<` alone. Tuples compare item by item, the first that differ deciding, and then by length
# (6.10.1). Where the items are known, so is where the item is found, and what the list holds after.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from bisect import bisect_left, bisect_right, insort

# --- Tuples: by the first items that differ, or else by length.
reveal_type((1, 2) < (1, 3))  # expect: Literal[True]
reveal_type((2, 0) < (1, 3))  # expect: Literal[False]
reveal_type((1,) < (1, 0))  # expect: Literal[True]
reveal_type((1, "a") >= (1, "a"))  # expect: Literal[True]
reveal_type(("b", 1) > ("a", None))  # expect: Literal[True]
reveal_type((1, (2, 3)) < (1, (2, 4)))  # expect: Literal[True]

# --- The first that equals it.
names = ["b", "a", "c", "a"]
reveal_type(names.index("a"))  # expect: Literal[1]
reveal_type(("x", "y").index("y"))  # expect: Literal[1]
reveal_type([(1, 1), (1, 2)].index((1, 2)))  # expect: Literal[1]
names.remove("a")
reveal_type(names[1])  # expect: Literal["c"]
reveal_type(names[2])  # expect: Literal["a"]
reveal_type(len(names))  # expect: Literal[3]

# --- Before, or after, those equal to it; between bounds.
reveal_type(bisect_left([1, 2, 2, 3], 2))  # expect: Literal[1]
reveal_type(bisect_right([1, 2, 2, 3], 2))  # expect: Literal[3]
reveal_type(bisect_left([1, 2, 2, 3], 2, 2))  # expect: Literal[2]
reveal_type(bisect_left([], 2))  # expect: Literal[0]


# --- A list kept in order by a key: each item is where its key goes.
class Field(object):
    made = 0

    def __init__(self, name, first=False):
        Field.made += 1
        self.name = name
        self.sort_key = (1 if first else 2, Field.made)


class InOrder(object):
    def __init__(self):
        self.keys = []
        self.items = []

    def __iter__(self):
        return iter(self.items)

    def insert(self, item):
        at = bisect_left(self.keys, item.sort_key)
        self.keys.insert(at, item.sort_key)
        self.items.insert(at, item)

    def remove(self, item):
        at = self.keys.index(item.sort_key)
        del self.items[at]
        del self.keys[at]


name, age, key = Field("name"), Field("age"), Field("key", True)
fields = InOrder()
fields.insert(name)
fields.insert(age)
fields.insert(key)
reveal_type(fields.items[0].name)  # expect: Literal["key"]
reveal_type(fields.items[2].name)  # expect: Literal["age"]
listed = list(fields)
reveal_type(len(listed))  # expect: Literal[3]
reveal_type(listed[0].name)  # expect: Literal["key"]
reveal_type(list(fields.items)[1].name)  # expect: Literal["name"]
reveal_type([field.name for field in fields][1])  # expect: Literal["name"]
fields.remove(name)
reveal_type(fields.items[1].name)  # expect: Literal["age"]
reveal_type(len(fields.items))  # expect: Literal[2]


# --- By a class's own `__lt__`, on equal ones after those there.
class Ranked(object):
    def __init__(self, rank, name):
        self.rank = rank
        self.name = name

    def __lt__(self, other):
        return self.rank < other.rank


ranked = [Ranked(1, "one"), Ranked(3, "three")]
insort(ranked, Ranked(1, "another"))
reveal_type(ranked[1].name)  # expect: Literal["another"]
reveal_type(ranked[2].name)  # expect: Literal["three"]


# --- What is not known decides nothing.
def place(items, item):
    items.insert(bisect_left(items, item), item)
    return items


some = [1, 3]
place(some, 5 + id(some) % 7)
reveal_type(some[0])  # expect: Literal[1]
reveal_type(len(some))  # expect: Literal[3]

# --- Sorted by those same comparisons, equal ones left as they were.
reveal_type(sorted([3, 1, 2])[0])  # expect: Literal[1]
reveal_type(sorted([(2, "a"), (1, "b")])[1])  # expect: tuple[Literal[2], Literal["a"]]
words = ["b", "c", "a"]
words.sort()
reveal_type(words[2])  # expect: Literal["c"]
