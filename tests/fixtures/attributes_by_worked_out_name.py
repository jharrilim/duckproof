# What keeps an object known when it is read or written under a name worked out as the program
# runs. `getattr(object, expr)` with the name an expression (`self._meta.pk.name`) evaluates
# it, and reads each name it may be, when those are known strings; a class is read the same
# way, under a name a variable holds. A property's setter is followed where the attribute is
# assigned on an object known (`@x.setter` or `property(get, set)`). Before, each handed the
# object, or the class with everything it holds, to code not followed.


class Meta(object):
    def __init__(self, pk):
        self.pk = pk


class Record(object):
    meta = Meta("id")

    def __init__(self):
        self.id = None
        self.name = "r"

    def get_id(self):
        return getattr(self, self.meta.pk)

    def set_id(self, value):
        setattr(self, self.meta.pk, value)

    key = property(get_id, set_id)

    @property
    def label(self):
        return self.name

    @label.setter
    def label(self, value):
        self.name = value.upper()


record = Record()
reveal_type(record.get_id())
record.key = 5
reveal_type(record.id)
record.label = "new"
reveal_type(record.name)
reveal_type(record)

field = "meta"
reveal_type(getattr(Record, field))
reveal_type(Record.meta.pk)
