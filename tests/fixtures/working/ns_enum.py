import enum, collections, dataclasses, typing
class C(enum.Enum):
    A = 1
    def go(self): return self.name, self.value, self._value_
class P(collections.namedtuple("P", "x y")):
    def go(self): return self.x, self._fields, self._asdict
class N(typing.NamedTuple):
    a: int
    def go(self): return self.a, self._fields
@dataclasses.dataclass
class D:
    a: int
    def go(self): return self.a, self.__dataclass_fields__
C.A.go(); P(1,2).go(); N(1).go(); D(1).go()
