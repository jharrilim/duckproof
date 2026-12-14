# Hands a function of its own to code not followed, but only while the settings are not
# ready: which, imported by its name below, they are.
import json

from registry import settings_box


def describe(item):
    return str(item)


if not settings_box.ready:
    json.dumps({}, default=describe)
