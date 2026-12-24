# `super().__init__()` with no arguments, in a class whose bases are all the project's and none
# of which defines `__init__` after it, calls `object.__init__`, which does nothing. It was taken
# to be a call of something unknown, handing it the object being made, which was then unknown:
# so was every object of nearly every class written for Python 2.
import os
import threading


class Plain(object):
    def __init__(self):
        super(Plain, self).__init__()
        self.closed = True


class Modern:
    def __init__(self):
        super().__init__()
        self.closed = True


reveal_type(Plain())
reveal_type(Modern().closed)
Plain().close()                           # error: no attribute `close`


# The next class's `__init__` is `threading.local`'s, which sets nothing on the object: it is
# made as `Plain` says.
class Local(Plain, threading.local):
    pass


reveal_type(Local())


# A missing attribute that a method of the class sets, read on a path that may not be taken
# while the object is made: it says when methods run, not that the name is wrong. Found in
# peewee's `Database.init`, which closes the connection only if it is open.
class Database(object):
    def __init__(self, name, state):
        self.state = state
        self.init(name)

    def init(self, name):
        if self.state:
            self.close()
        self.deferred = not name

    def close(self):
        return self.deferred


Database("db", os.environ.get("STATE"))
# An object of the library that defines neither `__bool__` nor `__len__` is true: that path is taken.
Database("db", threading.local())           # error: no attribute `deferred`
