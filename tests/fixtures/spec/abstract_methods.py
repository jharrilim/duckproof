# Decorators that hand back the function they are given, marked (Library Reference, `abc` and
# `typing`): `abstractmethod`, `final`. The method is the function written (8.7), called as any
# other by a class that inherits from it.
import abc
import typing
from abc import abstractmethod
from typing import final


class Shape(abc.ABC):
    unit = "cm"

    @abstractmethod
    def area(self):
        return 0

    @abc.abstractmethod
    def name(self, prefix):
        return prefix + "shape"

    @property
    @abstractmethod
    def sides(self):
        return 1

    @classmethod
    @abstractmethod
    def made(cls):
        return cls.unit

    @final
    def described(self):
        return self.name("a ")

    @typing.final
    def total(self, more):
        return self.area() + more


class Square(Shape):
    def area(self):
        return super().area() + 4

    def name(self, prefix):
        return prefix + "square"

    @property
    def sides(self):
        return super().sides + 3

    @classmethod
    def made(cls):
        return super().made() + "2"


square = Square()
reveal_type(square.area())  # expect: Literal[4]
reveal_type(square.described())  # expect: Literal["a square"]
reveal_type(square.total(1))  # expect: Literal[5]
reveal_type(square.sides)  # expect: Literal[4]
reveal_type(Square.made())  # expect: Literal["cm2"]
reveal_type(Shape.area(square))  # expect: Literal[0]
reveal_type(Shape.name(square, "a "))  # expect: Literal["a shape"]
reveal_type(Shape.area.__isabstractmethod__)  # expect: Literal[True]
reveal_type(hasattr(Square.area, "__isabstractmethod__"))  # expect: Literal[False]
reveal_type(Shape.total.__final__)  # expect: Literal[True]
