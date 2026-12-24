# 3.3.2.2 Invoking descriptors: a property is a data descriptor, which takes every assignment and
# deletion of its attribute; one without the function for it raises AttributeError.


def keep(self, value):
    self.kept = value


class Reading:
    kept = 0

    @property
    def plain(self):
        return self.kept

    @property
    def both(self):
        return self.kept

    @both.setter
    def both(self, value):
        self.kept = value

    @both.deleter
    def both(self):
        self.kept = -1

    called = property(lambda self: self.kept, None, None)
    filled = property(lambda self: self.kept).setter(keep)


class Own(Reading):
    plain = 1


def assigned(obj, name):
    try:
        setattr(obj, name, 5)
        return "went on"
    except AttributeError:
        return "caught"


one = Reading()
try:
    one.plain = 5
    outcome = "went on"
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
reveal_type(one.kept)  # expect: Literal[0]

try:
    one.plain += 5
    outcome = "went on"
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]

try:
    del one.plain
    outcome = "went on"
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]

try:
    one.called = 5
    outcome = "went on"
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]

# With the function, it is called.
one.both = 5
reveal_type(one.kept)  # expect: Literal[5]
del one.both
reveal_type(one.kept)  # expect: Literal[-1]
one.filled = 7
reveal_type(one.kept)  # expect: Literal[7]
try:
    del one.filled
    outcome = "went on"
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]

# What a subclass has in its place, that is no descriptor, leaves the assignment to the object.
own = Own()
own.plain = 5
reveal_type(own.plain)  # expect: Literal[5]

reveal_type(assigned(Reading(), "plain"))  # expect: Literal["caught"]
reveal_type(assigned(Reading(), "both"))  # expect: Literal["went on"]
reveal_type(Reading.plain.fset)  # expect: None
reveal_type(Reading.plain.fdel)  # expect: None
