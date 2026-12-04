# __set_name__ runs when the class body finishes and can add attributes to the owner.
class Desc:
    def __set_name__(self, owner, name):
        owner.extra = name


class C:
    d = Desc()


reveal_type(C().extra)   # duckproof: error missing-attribute   python: 'd'
