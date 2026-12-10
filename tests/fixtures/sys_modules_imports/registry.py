# Reaches into `sys.modules`, in a function nothing calls: a module read there could be given
# names, but only once the function runs.
import sys


def lookup(name):
    return sys.modules.get(name)
