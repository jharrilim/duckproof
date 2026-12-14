# Fills the registry as it runs: what it finds there depends on the program importing it.
from registry import REGISTRY


class Article(object):
    size = 3


REGISTRY.add("article", Article)
