# Imported by main.py: what it gives up on while it runs is reached while it is imported.
from unseen import register


class Holder(object):
    def __init__(self):
        self.items = []


def keep(holder):
    register(holder)


shared = Holder()
keep(shared)
