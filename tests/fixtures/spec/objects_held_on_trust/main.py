# An object a dict may hold is still in the dict, and nowhere else, where what the dict holds is
# not known on one path (3.1): nothing has got hold of it that could call its methods. One of
# those imports a module by a name not known, which could change the registry.
import importlib
import sys

from registry import registry


class Field(object):
    def load(self):
        return importlib.import_module(sys.argv[1])


memo = {}
memo[id(registry)] = Field()
memo[id(memo)] = [1]
either = memo if len(sys.argv) > 1000 else {}
if len(sys.argv) > 0:
    either["key"] = 1
more = 1
reveal_type(registry.ready)  # expect: Literal[True]


def scratch(key):
    held = {}
    held[id(key)] = Field()
    held[id(held)] = [key]
    return len(held)


class Cache(object):
    def __init__(self):
        self.held = {}


caches = [Cache()]
for arg in sys.argv:
    scratch(arg)
    caches.append(Cache())
for cache in caches:
    cache.held["key"] = 1
    more = 2
reveal_type(registry.ready)  # expect: Literal[True]
