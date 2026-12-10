import sys


class Replacement(object):
    kind = "replacement"


sys.modules[__name__] = Replacement()
