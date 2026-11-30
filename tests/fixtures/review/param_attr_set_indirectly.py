class E:
    pass


def via_alias(p):
    q = p
    q.x = 1
    return p.x


def via_closure(p):
    def init():
        p.x = 1

    init()
    return p.x


def via_list(p):
    for o in [p]:
        o.x = 1
    return p.x


def via_dict(p):
    p.__dict__["x"] = 1
    return p.x


via_alias(E())
via_closure(E())
via_list(E())
via_dict(E())
