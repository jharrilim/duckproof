import pack

__all__ = ["use"]


def use():
    # Defined while `pack.part` is still the module of `pack.first`.
    return pack.part.only_in_second()
