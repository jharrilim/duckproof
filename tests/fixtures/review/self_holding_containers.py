# A list or dict that holds itself: comparing or hashing goes through what it holds, each
# container once (this overflowed the stack).
items = []
items.append(items)
reveal_type(items in [items])
merged = {}
merged |= {"self": merged}
reveal_type("x" in [merged])
