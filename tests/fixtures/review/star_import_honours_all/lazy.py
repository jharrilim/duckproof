# PEP 562 lazy module: `from lazy import *` asks `__getattr__` for each name in `__all__`.
__all__ = ["heavy"]


def __getattr__(name):
    if name == "heavy":
        return "loaded lazily"
    raise AttributeError(name)
