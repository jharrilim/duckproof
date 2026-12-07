# An attribute one path sets and another does not is kept: what that path set, or not set at
# all. A read of it either raises or gives what was set, or, where the class has a value under
# the name, that. The object keeps everything else it holds, and a name no path sets is still
# reported. Before, such an attribute was dropped, the object marked as possibly holding
# anything, and what it held under the attribute forgotten: an object it held was lost to
# every other reader too.
import os


class Table(object):
    def __init__(self, name):
        self.name = name


class Column(object):
    def __init__(self, table):
        self.table = table


class Meta(object):
    label = "meta"

    def __init__(self):
        self.base = Column(Table("base"))
        if os.environ.get("EXTRA"):
            self.extra = Column(Table("extra"))
        if os.environ.get("LABEL"):
            self.label = 1


meta = Meta()
reveal_type(meta.base.table.name)
reveal_type(meta.extra.table.name)
reveal_type(meta.label)
meta.basex
