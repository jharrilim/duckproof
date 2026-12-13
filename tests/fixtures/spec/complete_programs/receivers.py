# Connects a receiver as it is imported, in whichever program imports it first.
from registry import saved


def on_save(**kwargs):
    return kwargs


saved.connect(on_save)
