# Connects a receiver as it is imported. Only admin.py imports it.
from registry import changed


def on_change(**kwargs):
    return kwargs


changed.connect(on_change)
