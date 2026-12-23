# `abc.ABC` is `class ABC(metaclass=ABCMeta): __slots__ = ()`: it gives the objects of a class that
# inherits from it nothing, so a method of the class is the one called on an object declared to
# be of it. Its metaclass still answers what the class lacks (`register`).
from abc import ABC


class Client:
    def wait_for(self, event):
        return event


class Mixin:
    pass


class Base(Mixin, ABC):
    pass


class Bot(Base, Client):
    pass


class Sharded(Client):
    pass


class AutoBot(Base, Sharded):
    pass


class Holder:
    def __init__(self, bot: Bot | AutoBot, solo: Bot):
        self.bot = bot
        self.solo = solo

    def go(self):
        self.bot.wait_for(1, bad=1)
        self.solo.wait_for(1, bad=1)


def f(bot: Bot | AutoBot):
    bot.wait_for(1, bad=1)


Base.register(int)
