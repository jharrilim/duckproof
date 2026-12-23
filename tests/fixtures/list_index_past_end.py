# Indexing a list followed item by item past its end raises `IndexError`.
import sys

columns = ["name", "size"]
kind = columns[2]  # error
last = columns[-1]  # fine

seen = []
for arg in sys.argv:
    seen.append(arg)
first = seen[0]  # fine: the loop may have added one


def add(items):
    items.append("owner")


add(columns)
owner = columns[2]  # fine: `add` put it there
