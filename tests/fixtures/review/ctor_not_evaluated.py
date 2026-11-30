class Node:
    def __init__(self, n):
        self.n = n
        self.child = Node(n - 1) if n > 0 else None


root = Node(4)
deep = root.child.child.child
reveal_type(hasattr(deep, "n"))
deep.n


class Star:
    def __init__(*args):
        args[0].x = 1


Star().x
