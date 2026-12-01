# An annotation's name is looked up among the MODULE's variables as they are when the call is
# checked. Python evaluates it where the function is defined: in the class body or enclosing
# function, and with what the name meant then.
class Node:
    pass


class Tree:
    class Node:                       # Tree.Node, which is what `Node` means in this class body
        pass

    def add(self, node: Node):
        return node


Tree().add(Tree.Node())               # pycheck: warning[type::annotation] `Node` is passed as `node`, which is declared `Node`.  Python: it is the declared class


def build():
    class Node:                       # a local class
        pass

    def add(node: Node):
        return node

    return add(Node())                # pycheck: warning[type::annotation].  Python: it is the declared class


build()


class Token:
    pass


def emit(token: Token):               # declared as the first `Token`
    return token


first = Token()


class Token:                          # the name is bound again afterwards
    pass


emit(first)                           # pycheck: warning[type::annotation] `Token` is passed as `token`, which is declared `Token`.  Python: `first` is an instance of the class the annotation named
