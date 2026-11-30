# What a class declares its instances to have, and functions that are only declared.
from typing import List, Optional


class Engine:
    power: int
    label: str = "engine"

    def start(self) -> bool: ...


class Car:
    wheels: int
    engine: Engine
    owner: Optional[str]

    def __init__(self, wheels: int) -> None:
        self.wheels = wheels
        self.trips: List[str] = []
        self.spare: Optional[Engine] = None


class Garage:
    def __init__(self, size: int) -> None: ...

    size: int
    cars: List[Car]

    def first(self) -> Car: ...

    def find(self, owner: str) -> Optional[Car]: ...

    def count(self) -> int:
        return len(self.cars)


# A function that is only declared gives what it is declared to return.
def load(path: str) -> Car: ...


def names() -> List[str]: ...


def anything(): ...


car = load("a")
reveal_type(car)
reveal_type(car.wheels)
reveal_type(car.engine)
reveal_type(car.engine.power)
reveal_type(car.engine.label)
reveal_type(car.owner)
reveal_type(car.trips)
reveal_type(car.spare)
reveal_type(car.engine.start())
reveal_type(names())
reveal_type(anything())

# What is worked out from it is a warning.
car.wheels + "s"
car.engine.power.missing
load(5)

# A constructor that is only declared makes what the class declares.
garage = Garage(2)
reveal_type(garage)
reveal_type(garage.size)
reveal_type(garage.cars)
reveal_type(garage.first().engine.power)
reveal_type(garage.find("a"))
reveal_type(garage.count())
Garage("big")

# An object the program makes itself is what it is, not what is declared.
real = Car(4)
reveal_type(real.wheels)
reveal_type(real.trips)
reveal_type(real.spare)
real.engine
