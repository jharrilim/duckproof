# A module whose body uses what another module holds: what it does depends on the program it is
# first imported in.
from registry import REGISTRY


class Article(object):
    size = 3


REGISTRY.add("article", Article)
DEFAULT = Article()
