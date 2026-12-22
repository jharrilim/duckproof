# An object only declared to be of a class, handed to code that is not followed: that code may
# change it, but what it is declared to hold, and what was written into it here, is still taken
# on trust, as it was before; and it may still be of a subclass.
from abc import abstractmethod
from typing import Any, Dict, Optional

from somewhere import keep


class Protocol:
    def send(self, data: bytes) -> None:
        pass


class Connection:
    def __init__(self, protocol: Protocol, offset: Optional[int] = None):
        self.protocol = protocol
        self.offset = offset
        self.offset = 0
        keep(self)
        reveal_type(self.protocol)
        reveal_type(self.offset)
        self.protocol.send(b"", b"")
        needs_int(self.offset)


def needs_int(number: int):
    return number


# Written to, `self` is still only declared to be a `Pool`: a subclass's getter may run.
class Pool:
    def __init__(self, config: Optional[int] = None):
        self.handler = config
        self.update(handler=self.handler)

    @property
    @abstractmethod
    def connection_kwargs(self) -> Dict[str, Any]:
        pass

    def update(self, handler: Optional[int] = None):
        if handler:
            self.connection_kwargs.update({"a": 1})


class RealPool(Pool):
    def __init__(self, **kwargs):
        self._kwargs = kwargs
        super().__init__()

    @property
    def connection_kwargs(self) -> Dict[str, Any]:
        return self._kwargs


# Called through an object that may be of a subclass, a method is still the one its class
# declares: what is passed is checked against what that one's parameters are declared to be.
class Node:
    pass


class Cluster:
    def __init__(self, size: int):
        self.size = size

    def record(self, connection: Node) -> None:
        pass

    def fresh(self, node: Optional[Node]):
        self.record(connection=node)

    def written(self, node: Optional[Node]):
        self.count = 1
        self.record(connection=node)


def outside(cluster: Cluster, node: Optional[Node]):
    cluster.record(connection=node)
