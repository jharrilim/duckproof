# `isinstance` is not decided when the object overrides `__class__` or a metaclass hooks
# `__instancecheck__`.
class Fake:
    __class__ = dict


def kind(v):
    if isinstance(v, dict):
        return "dict"
    return v.name


class Meta(type):
    def __instancecheck__(cls, inst):
        return hasattr(inst, "quack")


class Duck(metaclass=Meta):
    pass


class Robot:
    def quack(self):
        return "beep"


def speak(v):
    if isinstance(v, Duck):
        return v.quack()
    return v.missing


class Anything(Duck):
    pass


def f(obj):
    if isinstance(obj, Anything):
        v = 1
    return v


reveal_type(isinstance(Fake(), dict))
reveal_type(kind(Fake()))
reveal_type(speak(Robot()))
reveal_type(f(Robot()))
