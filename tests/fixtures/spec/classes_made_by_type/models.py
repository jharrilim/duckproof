class Meta(type):
    def __new__(mcs, name, bases, attrs):
        cls = super().__new__(mcs, name, bases, attrs)
        cls.made_by = "Meta"
        return cls

    def helper(cls):
        return 1


class Base(metaclass=Meta):
    kind = "base"


class Plain(object):
    kind = "plain"
