# `Node` comes from the star import until the class statement below binds it again: in the
# method, which runs later, it is this module's `Node`, which has `select`.
from lib import *


class Node(object):
    @classmethod
    def select(cls):
        return []

    def outgoing(self):
        return Node.select()


Node().outgoing()
