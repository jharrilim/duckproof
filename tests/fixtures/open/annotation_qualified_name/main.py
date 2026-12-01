# An annotation is read by its last name only: `models.Node` is looked up as `Node` in THIS module.
import models


class Node:                           # an unrelated class that happens to share the name
    pass


def visit(node: models.Node):
    return node.kind


visit(models.Node())                  # pycheck: warning[type::annotation] `Node` is passed as `node`, which is declared `Node`.  Python: it is exactly the declared class
