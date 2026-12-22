# Why what objects of a class hold under a name is not known, where a body is gone through as
# it is declared (`--why`): one class for each reason.
from somewhere import Unclear, make


class Channel:
    def send(self, data: bytes) -> None:
        pass


class NeverSet:
    def use(self):
        reveal_type(self.missing)


class FromPlain:
    def __init__(self, channel):
        self.channel = channel

    def use(self, other: Channel):
        reveal_type(self.channel)


class FromCall:
    def __init__(self, channel: Channel):
        self.channel = make(channel)

    def use(self):
        reveal_type(self.channel)


class SetElsewhere:
    def __init__(self, channel: Channel):
        self.kept = channel

    def use(self):
        reveal_type(self.kept)


def forget(anything):
    anything.kept = None


class OnlyNone:
    def __init__(self, channel: Channel):
        self.later = None

    def use(self):
        reveal_type(self.later)


class ByName:
    def __init__(self, channel: Channel, name: str):
        self.channel = channel
        setattr(self, name, 1)

    def use(self):
        reveal_type(self.channel)


class Counted:
    def __init__(self, channel: Channel):
        self.count = channel
        self.count += 1

    def use(self):
        reveal_type(self.count)




class DeclaredAsNothing:
    stream: Unclear

    def use(self):
        reveal_type(self.stream)
