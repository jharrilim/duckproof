# A loop that calls a function that defines a class settles. Each pass's call made a new
# class, and the frame its methods close over held one more class each time, so no two
# passes ended alike; once out of passes, the loop took nothing the program held as known.
# Found in Ansible, where `safe_eval` defines `CleansingNodeVisitor`, whose method reads the
# function's variables, and `template` reaches it from loops over handlers.
import ast
import sys

SETTINGS = {"mode": "fast"}


def check(expr):
    allowed = ("a", "b")

    class Visitor(ast.NodeVisitor):
        def visit(self, node):
            return node in allowed

    visitor = Visitor()
    return visitor.visit(expr)


def check_all(exprs):
    found = []
    for expr in exprs:
        if check(expr):
            found.append(expr)
    return SETTINGS["mode"]


reveal_type(check_all(sys.argv[1:]))  # Literal["fast"]
reveal_type(SETTINGS)  # dict[str, str]
