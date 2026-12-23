# what tells the classes apart is no longer known
class Node:
    kind = 0
    def __init__(self): self.owner = None
class Doc(Node):
    kind = 1
    def __init__(self): super().__init__(); self.ids = {}
class El:
    kind = 0
    def __init__(self): self.owner = None
def clear(n):
    if n.kind == 1: n.ids.clear()
    elif n.owner: n.owner.ids.clear()
el = El(); print(el); clear(el); clear(Doc())
def outer(v):
    if isinstance(v, El): inner(v)
def inner(v):
    if v.kind == 1: return v.ids
    if hasattr(v, "maybe_it"): return v.maybe_it
outer(el); inner(Doc())
def own():
    e = El(); print(e)
    if hasattr(e, "has_it"): return e.has_it
own()
