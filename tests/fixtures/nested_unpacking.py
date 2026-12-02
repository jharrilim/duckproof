# Unpacking into tuples nested in the target, in a `for`, an assignment and a comprehension.
# Before, such a statement was not modelled: the names in it were `Unknown`, and so was
# every object it read, a class tested with `isinstance` included.


class Node(object):
    def clone(self):
        return self


# What `tag` requires of `items` is kept, though it rests on `Node`, which it makes: the loop
# in `kept` does not hand `Node` to code that is not followed. Before, it was taken to, the
# requirement was dropped, and only following the call found that `tag(None)` fails.
def tag(items):
    node = Node()
    for item in items:
        node = node.clone()
    return node


def kept(plan, row):
    out = []
    for i, (name, keys) in enumerate(plan):
        reveal_type(i)  # int
        if not isinstance(row, Node):
            out.append(name)
    return out


pairs = [(1, ("a", 2.5))]
for n, (s, f) in pairs:
    reveal_type(n)  # Literal[1]
    reveal_type(s)  # Literal["a"]
    reveal_type(f)  # Literal[2.5]

a, (b, (c, d)) = 1, ("x", (2.5, None))
reveal_type(a)  # Literal[1]
reveal_type(b)  # Literal["x"]
reveal_type(c)  # Literal[2.5]
reveal_type(d)  # None

shouted = [s + "!" for n, (s, f) in pairs if f > 1]
reveal_type(shouted)  # list[Literal["a!"]]


tag([1, 2])
tag(None)  # error: `None` is not iterable
