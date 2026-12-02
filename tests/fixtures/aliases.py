# Another name for a parameter (`q = p`): what the body does through it, it does to the
# parameter, so it is what callers must provide.
class Plain(object):
    pass


class Named(object):
    name = "n"


def aliased(p):
    q = p
    return q.name


reveal_type(aliased)  # (p: Protocol[name]) -> Unknown
aliased(Named())
aliased(Plain())  # error: missing attribute `name`


# Through a chain of names.
def chained(p):
    q = p
    r = q
    return r.name


chained(Plain())  # error: missing attribute `name`


# Narrowing through the other name narrows the parameter: `None` is accepted.
def narrowed(p):
    q = p
    if q is None:
        return None
    return q.name


reveal_type(narrowed)  # (p: None | Protocol[name]) -> Unknown
narrowed(None)
narrowed(Plain())  # error: missing attribute `name`


# An attribute set through the other name is the parameter's own: not required of callers.
def set_then_read(p):
    q = p
    q.name = "x"
    return p.name


set_then_read(Plain())


# Tested through the other name, as for the parameter itself.
def guarded(p):
    q = p
    if hasattr(q, "name"):
        return q.name
    return None


guarded(Plain())


# Looping over the other name requires of the parameter's elements.
def names(items):
    seq = items
    return [item.name for item in seq]


names([Named()])
names([Plain()])  # error: its elements: missing attribute `name`


# Once either name is bound to something else, they are two variables again.
def rebound(p, flag):
    q = p
    if flag:
        q = Named()
    return q.name


def param_rebound(p):
    q = p
    p = Named()
    return p.name


reveal_type(rebound)  # (p: Unknown, flag: Unknown) -> Unknown
reveal_type(param_rebound)  # (p: Unknown) -> str
