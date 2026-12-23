# A private attribute set through `self` that nothing in the project reads, beside one close to
# it that is read: likely a misspelling. Python makes a new attribute, and what reads the
# intended one sees an older value. A warning: code outside the project may read it. Found by
# misspelling attributes peewee's `__init__` methods set, which neither pyright nor the other
# checks report.
from unseen import Base  # code the checker cannot see


class Query:
    _coerce = True

    def __init__(self):
        self._cte_list = None

    def coerce(self, flag=True):
        self._coerec = flag               # warning: `_coerce` is read

    def with_cte(self, *ctes):
        self._cte_lsit = list(ctes)       # warning: `_cte_list` is read

    def sql(self):
        if self._coerce and self._cte_list:
            return "WITH"
        return ""


class Fine:
    __slots__ = ("_named_in_slots", "__dict__")

    def __init__(self, geometry, value):
        self._base_geom = geometry        # kept to hold a reference: nothing close is read
        self._named_in_slots = value      # named in a string
        self._count = 0
        self._z = 1

    def bump(self):
        self._count += 1                  # read by `+=`
        self._zz = 2                      # `_z` is too short to say much
        self.__hidden = 3                 # mangled: not checked
        self.public_nmae = 4              # public: code outside may read it


class Framework(Base):
    def __init__(self):
        self._statee = None               # a base outside the project may read it

    def state(self):
        return self._state


# `__getattr__` answers only for what is missing: here it hides the mistake, answering for
# `_coerce` when it was never set. Found in peewee's `Function`.
class Function:
    def __init__(self, name, coerce=True):
        if name == "sum":
            self._coerec = False          # warning: `_coerce` is read
        else:
            self._coerce = coerce

    def __getattr__(self, attr):
        return lambda *args: attr

    def coerces(self):
        return self._coerce


class Reader:
    def read(self):
        return getattr(self, "_by_string")

    def set(self):
        self._by_strings = 1              # warning: `_by_string` is read
