# Generic classes of the standard library: what their type variables stand for is followed
# from the stub's annotations, through the bases that bind them.
import email
import inspect
import re


def area(width, height=1):
    return width * height


parameters = inspect.signature(area).parameters
reveal_type(parameters)
reveal_type(parameters.values())
reveal_type(parameters["width"])

# Looping over an object of a stub class gives what its `__iter__` declares.
for parameter in parameters.values():
    reveal_type(parameter)
    reveal_type(parameter.kind)
    parameter.kidn
for name in parameters.keys():
    reveal_type(name)
for name, parameter in parameters.items():
    reveal_type(name)
    reveal_type(parameter)
    parameter.defualt

# What a stub declares, taken apart, still rests on it: a warning, not an error.
for name, parameter in parameters.items():
    name + 1

# A stub may say what they stand for itself.
message = email.message_from_string("To: a@example.com\n\nhi")
reveal_type(message)

# Overloads that differ only in what the type variables stand for agree on the class.
reveal_type(re.match("a", "abc"))


# A stub that declares a class its module has subclasses of may mean any of them: nothing is
# said of an attribute it lacks. A test with `isinstance` says which.
import ast


def names(tree):
    found = []
    for node in ast.walk(tree):
        reveal_type(node)
        node.lineno
        if isinstance(node, ast.Name):
            reveal_type(node)
            found.append(node.id)
            node.idd
    return found


# Objects of different stub classes stay apart in a union.
from xml.dom.minidom import parseString

document = parseString("<a/>")
reveal_type(document.childNodes)
