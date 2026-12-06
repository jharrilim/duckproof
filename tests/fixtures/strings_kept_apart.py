# A value that may be one of a few strings is each of them, up to eight, rather than any string:
# a few names, of keys or attributes, are what code often goes through one by one (peewee's
# column names). More than eight, or a string not known among them, is a string. Where the
# passes of a loop are joined, a string that is still changing is a string, so the loop settles.
import os

choice = "id" if os.environ.get("CHOICE") else "content"
reveal_type(choice)
names = []
for name in ["id", "content", "post_id"]:
    names.append(name)
reveal_type(names)

text = "a"
count = 0
while count < 10:
    text = text + "b"
    count += 1
reveal_type(text)

# Replacing an element: which string is left is not known, but a string is.
pairs = {}
for name in ["a", "b"]:
    pairs[1] = name
reveal_type(pairs)


# A `staticmethod` (or `classmethod`) on the class does not take a value written on an object
# under its name, as a property does: setting attributes by name goes on as for any object.
class Node(object):
    @staticmethod
    def copy(method):
        return method


class Table(Node):
    def __init__(self, columns):
        self.database = "db"
        for column in columns:
            setattr(self, column, len(column))


table = Table(["id" if os.environ.get("ID") else "content"])
reveal_type(table.database)
