# An annotation in a class body says what the class holds under the name. Where that is an object with
# a `__get__`, reading the name through an instance gives what `__get__` returns (3.3.2.2), not the
# object. An annotation on `self.name` says what the instance holds, whose `__get__` nothing calls.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
from typing import TYPE_CHECKING, Any, ClassVar, Generic, Optional, TypeVar

T = TypeVar("T")


class Prop:
    size = 3


class Real(Generic[T]):
    marked = "descriptor"

    def __get__(self, instance, owner):
        return Prop()


# As SQLAlchemy writes it: only type checkers are told of the `__get__`.
class Hidden(Generic[T]):
    if TYPE_CHECKING:

        def __get__(self, instance: object, owner: Any) -> T: ...


class Inherits(Hidden[T]):
    pass


class Plain:
    kept = 1


class Holder:
    real: Real[Prop] = Real()
    either: "Optional[Real[Prop]]" = Real()
    shared: ClassVar[Real[Prop]] = Real()
    plain: Plain
    if TYPE_CHECKING:
        hidden: Hidden[Prop]
        inherits: Inherits[Prop]

    def __init__(self, plain: Plain):
        self.own: Real[Prop] = Real()
        self.plain = plain
        self.hidden = Prop()
        self.inherits = Prop()

    def read(self):
        reveal_type(self.real.size)  # expect: Literal[3]
        reveal_type(self.either.size)  # expect: Literal[3]
        reveal_type(self.shared.size)  # expect: Literal[3]
        reveal_type(self.plain.kept)  # expect: Literal[1]
        reveal_type(self.hidden.size)  # expect: Literal[3]
        reveal_type(self.inherits.size)  # expect: Literal[3]
        # The instance's own: the object itself.
        reveal_type(self.own.marked)  # expect: Literal["descriptor"]


def read(holder: Holder):
    reveal_type(holder.real.size)  # expect: Literal[3]
    reveal_type(holder.hidden.size)  # expect: Literal[3]
    reveal_type(holder.own.marked)  # expect: Literal["descriptor"]


Holder(Plain()).read()
read(Holder(Plain()))
