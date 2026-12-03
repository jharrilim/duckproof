# Reaches into `sys.modules`: any module may be given names through it, though rarely is.
import sys


def lookup(name):
    return sys.modules.get(name)
