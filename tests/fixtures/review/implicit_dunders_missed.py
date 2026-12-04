# Dunders the language (or a builtin) calls that the checker does not run and does not
# forget anything for. Each line: duckproof says `None`, Python gives the string.
class Z:
    def __init__(self):
        self.d = None

    def __radd__(self, o): self.d = "radd"; return 1
    def __bool__(self): self.d = "bool"; return True
    def __lt__(self, o): self.d = "lt"; return True
    def __eq__(self, o): self.d = "eq"; return True
    def __hash__(self): self.d = "hash"; return 1
    def __repr__(self): self.d = "repr"; return ""
    def __format__(self, s): self.d = "format"; return ""
    def __index__(self): self.d = "index"; return 1


z = Z(); sum([z]); reveal_type(z.d)            # 'radd'
z = Z(); any([z]); reveal_type(z.d)            # 'bool'
z = Z(); sorted([z, z]); reveal_type(z.d)      # 'lt'
z = Z(); min(z, z); reveal_type(z.d)           # 'lt'
z = Z(); l = [z]; l.sort(); reveal_type(z.d)   # None in Python too (one element): control
z = Z(); l = [z]; l.index(5); reveal_type(z.d) # 'eq'
z = Z(); l = [z]; l == [5]; reveal_type(z.d)   # 'eq'
z = Z(); t = (z,); t == (5,); reveal_type(z.d) # 'eq'
z = Z(); s = {z}; reveal_type(z.d)             # 'hash'
z = Z(); s = {z: 1}; reveal_type(z.d)          # 'hash'
z = Z(); s = set(); s.add(z); reveal_type(z.d) # 'hash'
z = Z(); print([z]); reveal_type(z.d)          # 'repr'
z = Z(); str((z,)); reveal_type(z.d)           # 'repr'
z = Z(); range(z); reveal_type(z.d)            # 'index'
z = Z(); [1, 2][z]; reveal_type(z.d)           # 'index'
z = Z(); format(z); reveal_type(z.d)           # duckproof: Literal["repr"]   python: 'format'

# The same when the dunder changes something other than its own object.
class Box:
    def __init__(self):
        self.v = 1


b1 = Box(); b2 = Box(); b3 = Box(); b4 = Box(); b5 = Box(); b6 = Box()


class It:
    def __iter__(self): return self
    def __next__(self): b1.v = "next"; raise StopIteration


for _ in It():
    pass
reveal_type(b1.v)                              # duckproof: Literal[1]   python: 'next'


class Ctx:
    def __enter__(self): b2.v = "enter"; return self
    def __exit__(self, *a): return True


with Ctx():
    pass
reveal_type(b2.v)                              # duckproof: Literal[1]   python: 'enter'


class Base:
    def __init_subclass__(cls): b3.v = "init_subclass"


class Derived(Base):
    pass


reveal_type(b3.v)                              # duckproof: Literal[1]   python: 'init_subclass'


class Lazy:
    def __getattr__(self, name): b4.v = "getattr"; return 1


Lazy().missing
reveal_type(b4.v)                              # 'getattr': `__getattr__` is followed now


class New:
    def __new__(cls): b5.v = "new"; return object.__new__(cls)


New()
reveal_type(b5.v)                              # duckproof: Literal[1]   python: 'new'


class Desc:
    def __get__(self, obj, owner=None): b6.v = "get"; return 1


class HasDesc:
    d = Desc()


HasDesc().d
reveal_type(b6.v)                              # duckproof: Literal[1]   python: 'get'
