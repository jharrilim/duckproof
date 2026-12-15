import typing as t


class Node:
    def visit(self) -> None:
        pass


# Named as one of `typing`'s is, and another class.
class List(Node):
    def __init__(self, items: t.List[Node]) -> None:
        self.items = items
